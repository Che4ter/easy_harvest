//! Work-day edit mode (midnight-split spec, "Edit mode"): each field keeps the
//! stored value it was opened with, so an unchanged field saves as it was;
//! a changed field is parsed and gets the offset of its wall time in the zone.

use std::fmt;

use easy_harvest_core::state::midnight_split::midnight_offset;
use easy_harvest_core::state::work_day::{Break, DayEnd, Stamp, WorkDay};
use easy_harvest_core::time::{Date, Time, Timestamp, Zone};

/// The text an end field takes for a day or break ending at midnight.
const MIDNIGHT_INPUT: &str = "24:00";

/// One time field of the edit form with the stored value it was opened with.
#[derive(Debug, Clone, Default)]
pub struct EditField {
    pub input: String,
    /// The text first shown; the field is unchanged while `input` equals it.
    shown: String,
    /// The stored value (seconds, offset, 24:00 flag) the field was opened with.
    origin: Option<Stamp<DayEnd>>,
}

/// Which side of a span a field sets: only an end may be 24:00.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Start,
    End,
}

impl EditField {
    /// A field showing a stored value (`HH:MM`, `24:00`), or empty.
    #[must_use]
    pub fn opened(origin: Option<Stamp<DayEnd>>) -> Self {
        let shown = origin.map_or_else(String::new, |o| o.value.hh_mm());
        Self {
            input: shown.clone(),
            shown,
            origin,
        }
    }

    /// A field with typed text and no stored value: a new break, or a test.
    #[must_use]
    pub fn typed(text: &str) -> Self {
        Self {
            input: text.to_owned(),
            ..Self::default()
        }
    }

    /// The input still reads as first shown.
    #[must_use]
    pub fn is_unchanged(&self) -> bool {
        self.input == self.shown
    }

    /// The value this field saves on `date`: the stored value while unchanged,
    /// `None` when empty, otherwise the typed time with its offset in `zone`.
    /// `"24:00"` is accepted only in an end field.
    ///
    /// # Errors
    /// [`EditError::InvalidTimes`] (labelled by `kind`) for text that is not
    /// a time, [`EditError::SkippedByDst`] for a time a switch skips.
    pub fn resolve(
        &self,
        kind: FieldKind,
        date: Date,
        zone: &Zone,
    ) -> Result<Option<Stamp<DayEnd>>, EditError> {
        if self.is_unchanged() {
            return Ok(self.origin);
        }
        if self.input.is_empty() {
            return Ok(None);
        }
        if kind == FieldKind::End && self.input == MIDNIGHT_INPUT {
            return Ok(Some(Stamp::new(
                DayEnd::Midnight,
                midnight_offset(zone, date),
            )));
        }
        let invalid = || {
            EditError::InvalidTimes(vec![match kind {
                FieldKind::Start => "Invalid start time",
                FieldKind::End => "Invalid end time",
            }])
        };
        let time = Time::parse_hh_mm(&self.input).ok_or_else(invalid)?;
        let offset = zone
            .offset_of_wall_time(date, time)
            .ok_or(EditError::SkippedByDst { date, time })?;
        Ok(Some(Stamp::new(DayEnd::At(time), Some(offset))))
    }

    /// [`Self::resolve`] for a start field, which never yields 24:00.
    fn resolve_start(&self, date: Date, zone: &Zone) -> Result<Option<Stamp<Time>>, EditError> {
        match self.resolve(FieldKind::Start, date, zone)? {
            None => Ok(None),
            Some(Stamp {
                value: DayEnd::At(time),
                offset,
            }) => Ok(Some(Stamp::new(time, offset))),
            Some(Stamp {
                value: DayEnd::Midnight,
                ..
            }) => Err(EditError::InvalidTimes(vec!["Invalid start time"])),
        }
    }
}

/// The two fields of one break.
#[derive(Debug, Clone, Default)]
pub struct BreakFields {
    pub start: EditField,
    pub end: EditField,
}

/// The work-day edit form.
#[derive(Debug, Clone, Default)]
pub struct WorkDayEditState {
    pub edit_mode: bool,
    pub start: EditField,
    pub end: EditField,
    pub breaks: Vec<BreakFields>,
}

impl WorkDayEditState {
    /// The form opened on `day`, each field carrying its stored value.
    #[must_use]
    pub fn open(day: &WorkDay) -> Self {
        Self {
            edit_mode: true,
            start: EditField::opened(day.start_stamp().map(start_as_end)),
            end: EditField::opened(day.end_stamp()),
            breaks: day
                .breaks
                .iter()
                .map(|b| BreakFields {
                    start: EditField::opened(Some(start_as_end(b.start_stamp()))),
                    end: EditField::opened(b.end_stamp()),
                })
                .collect(),
        }
    }
}

fn start_as_end(stamp: Stamp<Time>) -> Stamp<DayEnd> {
    Stamp::new(DayEnd::At(stamp.value), stamp.offset)
}

/// Why an edit cannot be saved; `Display` is the banner text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    InvalidTimes(Vec<&'static str>),
    EndNotAfterStart,
    InvalidBreaks,
    BreakStartOutsideDay,
    BreakEndAfterDayEnd,
    SkippedByDst { date: Date, time: Time },
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTimes(fields) => write!(f, "{} (use HH:MM)", fields.join(", ")),
            Self::EndNotAfterStart => f.write_str("End time must be after start time"),
            Self::InvalidBreaks => f.write_str("Invalid break times (use HH:MM, start < end)"),
            Self::BreakStartOutsideDay => {
                f.write_str("Each break must start within the work day (start..end)")
            }
            Self::BreakEndAfterDayEnd => {
                f.write_str("Break end time must not exceed the work day end time")
            }
            Self::SkippedByDst { date, time } => write!(
                f,
                "{} does not exist on {}: the clocks skip that hour (daylight saving time)",
                time.hh_mm(),
                date.swiss()
            ),
        }
    }
}

/// `day` with the edited times and breaks. Checks run in order: field
/// syntax and DST, end after start, each break, breaks within the day; every
/// comparison is between instants on `day.date`. A zero-length break is
/// dropped.
///
/// # Errors
/// The first [`EditError`] found.
pub(crate) fn apply_edit(
    edit: &WorkDayEditState,
    day: &WorkDay,
    zone: &Zone,
) -> Result<WorkDay, EditError> {
    let date = day.date;
    let (start, end) = resolve_envelope(edit, date, zone)?;
    let start_at = start.and_then(|s| s.instant(date, zone));
    let end_at = end.and_then(|e| e.instant(date, zone));
    if let (Some(s), Some(e)) = (start_at, end_at)
        && e <= s
    {
        return Err(EditError::EndNotAfterStart);
    }

    let mut breaks = Vec::with_capacity(edit.breaks.len());
    for fields in &edit.breaks {
        if let Some(b) = resolve_break(fields, date, zone)? {
            breaks.push(b);
        }
    }

    if let (Some(ws), Some(we)) = (start_at, end_at) {
        for b in &breaks {
            let bs = b.start_stamp().instant(date, zone);
            if bs.is_none_or(|bs| bs < ws || bs >= we) {
                return Err(EditError::BreakStartOutsideDay);
            }
            if b.end_stamp()
                .and_then(|e| e.instant(date, zone))
                .is_some_and(|be| be > we)
            {
                return Err(EditError::BreakEndAfterDayEnd);
            }
        }
    }

    let mut saved = day.clone();
    saved.set_start(start);
    saved.set_end(end);
    saved.breaks = breaks;
    Ok(saved)
}

/// The resolved start and end of the day.
type Envelope = (Option<Stamp<Time>>, Option<Stamp<DayEnd>>);

/// The start and end fields; invalid fields are reported together, before a
/// time DST skips.
fn resolve_envelope(
    edit: &WorkDayEditState,
    date: Date,
    zone: &Zone,
) -> Result<Envelope, EditError> {
    match (
        edit.start.resolve_start(date, zone),
        edit.end.resolve(FieldKind::End, date, zone),
    ) {
        (Ok(start), Ok(end)) => Ok((start, end)),
        (Err(EditError::InvalidTimes(mut a)), Err(EditError::InvalidTimes(b))) => {
            a.extend(b);
            Err(EditError::InvalidTimes(a))
        }
        (Err(e @ EditError::InvalidTimes(_)), _) | (_, Err(e @ EditError::InvalidTimes(_))) => {
            Err(e)
        }
        (Err(e), _) | (_, Err(e)) => Err(e),
    }
}

/// One break, or `None` for a zero-length one. A missing start, unparsable
/// text or an end before the start is [`EditError::InvalidBreaks`].
fn resolve_break(
    fields: &BreakFields,
    date: Date,
    zone: &Zone,
) -> Result<Option<Break>, EditError> {
    let as_break_error = |e: EditError| match e {
        EditError::InvalidTimes(_) => EditError::InvalidBreaks,
        other => other,
    };
    let start = fields
        .start
        .resolve_start(date, zone)
        .map_err(as_break_error)?
        .ok_or(EditError::InvalidBreaks)?;
    let end = fields
        .end
        .resolve(FieldKind::End, date, zone)
        .map_err(as_break_error)?;
    if let Some(end) = end {
        let span: Option<(Timestamp, Timestamp)> =
            start.instant(date, zone).zip(end.instant(date, zone));
        match span {
            Some((s, e)) if s == e => return Ok(None),
            Some((s, e)) if s < e => {}
            _ => return Err(EditError::InvalidBreaks),
        }
    }
    Ok(Some(Break::new(start, end)))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::time::UtcOffset;

    fn zurich() -> Zone {
        Zone::named("Europe/Zurich").unwrap()
    }

    fn utc() -> Zone {
        Zone::utc()
    }

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }

    fn t(h: u32, m: u32) -> Time {
        Time::new(h, m, 0).unwrap()
    }

    fn off(hours: i32) -> UtcOffset {
        UtcOffset::from_seconds(hours * 3600).unwrap()
    }

    /// An edit state of an empty record with the given typed start and end.
    fn typed(start: &str, end: &str) -> WorkDayEditState {
        WorkDayEditState {
            edit_mode: true,
            start: EditField::typed(start),
            end: EditField::typed(end),
            breaks: Vec::new(),
        }
    }

    fn typed_break(start: &str, end: &str) -> BreakFields {
        BreakFields {
            start: EditField::typed(start),
            end: EditField::typed(end),
        }
    }

    #[test]
    fn unchanged_fields_keep_seconds_offset_and_flag() {
        let mut day = WorkDay::new(d(2025, 1, 14));
        day.set_start(Some(Stamp::new(
            Time::new(21, 0, 17).unwrap(),
            Some(off(1)),
        )));
        day.set_end(Some(Stamp::new(DayEnd::Midnight, Some(off(1)))));
        let saved = apply_edit(&WorkDayEditState::open(&day), &day, &zurich()).unwrap();
        assert_eq!(saved.start_stamp(), day.start_stamp());
        assert_eq!(saved.end_stamp(), day.end_stamp());
        assert!(saved.ends_at_midnight);
    }

    #[test]
    fn deleting_a_break_keeps_the_next_breaks_stored_values() {
        let mut day = WorkDay::new(d(2025, 1, 14));
        day.set_start(Some(Stamp::new(t(8, 0), Some(off(1)))));
        day.set_end(Some(Stamp::new(DayEnd::At(t(17, 0)), Some(off(1)))));
        day.breaks.push(Break::new(
            Stamp::new(t(10, 0), Some(off(1))),
            Some(Stamp::new(DayEnd::At(t(10, 15)), Some(off(1)))),
        ));
        let second = Break::new(
            Stamp::new(Time::new(12, 0, 42).unwrap(), Some(off(1))),
            Some(Stamp::new(
                DayEnd::At(Time::new(12, 30, 5).unwrap()),
                Some(off(1)),
            )),
        );
        day.breaks.push(second.clone());
        let mut edit = WorkDayEditState::open(&day);
        edit.breaks.remove(0);
        let saved = apply_edit(&edit, &day, &zurich()).unwrap();
        assert_eq!(saved.breaks.len(), 1);
        assert_eq!(saved.breaks[0].start_stamp(), second.start_stamp());
        assert_eq!(saved.breaks[0].end_stamp(), second.end_stamp());
    }

    #[test]
    fn end_field_accepts_24_00_and_start_field_rejects_it() {
        let day = WorkDay::new(d(2025, 1, 14));
        let saved = apply_edit(&typed("21:00", "24:00"), &day, &zurich()).unwrap();
        assert_eq!(saved.day_end(), Some(DayEnd::Midnight));
        assert!(saved.ends_at_midnight);
        assert_eq!(saved.end_offset, Some(off(1)));
        assert_eq!(saved.start_offset, Some(off(1)));

        let err = apply_edit(&typed("24:00", ""), &day, &zurich()).unwrap_err();
        assert_eq!(err, EditError::InvalidTimes(vec!["Invalid start time"]));
    }

    #[test]
    fn changed_or_emptied_end_clears_the_midnight_flag() {
        let mut day = WorkDay::new(d(2025, 1, 14));
        day.set_start(Some(Stamp::new(t(21, 0), Some(off(1)))));
        day.set_end(Some(Stamp::new(DayEnd::Midnight, Some(off(1)))));
        let mut edit = WorkDayEditState::open(&day);

        edit.end.input = "23:00".into();
        let saved = apply_edit(&edit, &day, &zurich()).unwrap();
        assert!(!saved.ends_at_midnight);
        assert_eq!(
            saved.end_stamp(),
            Some(Stamp::new(DayEnd::At(t(23, 0)), Some(off(1))))
        );

        edit.end.input = String::new();
        let saved = apply_edit(&edit, &day, &zurich()).unwrap();
        assert_eq!(saved.end_stamp(), None);
        assert!(!saved.ends_at_midnight);
    }

    #[test]
    fn typed_time_in_the_repeated_october_hour_takes_the_earlier_offset() {
        let day = WorkDay::new(d(2026, 10, 25));
        let saved = apply_edit(&typed("02:30", ""), &day, &zurich()).unwrap();
        assert_eq!(saved.start_offset, Some(off(2)));
    }

    #[test]
    fn typed_time_in_the_skipped_march_hour_is_rejected() {
        let day = WorkDay::new(d(2026, 3, 29));
        let err = apply_edit(&typed("02:30", ""), &day, &zurich()).unwrap_err();
        assert_eq!(
            err,
            EditError::SkippedByDst {
                date: d(2026, 3, 29),
                time: t(2, 30)
            }
        );
        assert!(err.to_string().contains("daylight saving"));
        assert!(err.to_string().starts_with("02:30 does not exist on "));
    }

    #[test]
    fn a_24_00_end_is_after_every_break() {
        let day = WorkDay::new(d(2025, 1, 14));
        let mut edit = typed("21:00", "24:00");
        edit.breaks.push(typed_break("23:30", "24:00"));
        let saved = apply_edit(&edit, &day, &utc()).unwrap();
        assert_eq!(saved.breaks.len(), 1);
        assert!(saved.breaks[0].ends_at_midnight);
    }

    #[test]
    fn validation_compares_instants_in_the_repeated_hour() {
        let mut day = WorkDay::new(d(2026, 10, 25));
        day.set_end(Some(Stamp::new(DayEnd::At(t(2, 10)), Some(off(1)))));
        let mut edit = WorkDayEditState::open(&day);
        edit.start = EditField::typed("00:00");
        edit.breaks.push(typed_break("02:20", "02:40"));
        let saved = apply_edit(&edit, &day, &zurich()).unwrap();
        assert_eq!(saved.end_stamp(), day.end_stamp());
        assert_eq!(saved.breaks[0].start_offset, Some(off(2)));
    }

    #[test]
    fn opened_fields_show_24_00_and_stored_minutes() {
        let mut day = WorkDay::new(d(2025, 1, 14));
        day.set_start(Some(Stamp::new(
            Time::new(21, 0, 17).unwrap(),
            Some(off(1)),
        )));
        day.set_end(Some(Stamp::new(DayEnd::Midnight, Some(off(1)))));
        let edit = WorkDayEditState::open(&day);
        assert!(edit.edit_mode);
        assert_eq!(
            (edit.start.input.as_str(), edit.end.input.as_str()),
            ("21:00", "24:00")
        );
        assert!(edit.start.is_unchanged() && edit.end.is_unchanged());
    }

    #[test]
    fn checks_keep_their_order_and_texts() {
        let day = WorkDay::new(d(2025, 1, 14));
        let err = apply_edit(&typed("9", "x"), &day, &utc()).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Invalid start time, Invalid end time (use HH:MM)"
        );
        let err = apply_edit(&typed("17:00", "09:00"), &day, &utc()).unwrap_err();
        assert_eq!(err, EditError::EndNotAfterStart);

        let mut edit = typed("09:00", "17:00");
        edit.breaks.push(typed_break("12:00", "11:00"));
        assert_eq!(
            apply_edit(&edit, &day, &utc()).unwrap_err(),
            EditError::InvalidBreaks
        );
        edit.breaks[0] = typed_break("", "11:00");
        assert_eq!(
            apply_edit(&edit, &day, &utc()).unwrap_err(),
            EditError::InvalidBreaks
        );
        edit.breaks[0] = typed_break("08:00", "08:30");
        assert_eq!(
            apply_edit(&edit, &day, &utc()).unwrap_err(),
            EditError::BreakStartOutsideDay
        );
        edit.breaks[0] = typed_break("16:00", "18:00");
        assert_eq!(
            apply_edit(&edit, &day, &utc()).unwrap_err(),
            EditError::BreakEndAfterDayEnd
        );
        edit.breaks[0] = typed_break("12:00", "12:00");
        assert!(apply_edit(&edit, &day, &utc()).unwrap().breaks.is_empty());
    }
}

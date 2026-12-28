//! Work-day edit mode (midnight-split spec, "Edit mode"): each field keeps the
//! stored value it was opened with, so an unchanged field saves as it was;
//! a changed field is parsed and gets the offset of its wall time in the zone,
//! or the stored offset on a day recorded in another time zone.
//! The form shows whole minutes, so the checks ignore a difference in seconds.

use std::fmt;

use easy_harvest_core::state::later_fields::LaterFields;
use easy_harvest_core::state::midnight_split::midnight_offset;
use easy_harvest_core::state::work_day::{Break, DayEnd, Stamp, WorkDay};
use easy_harvest_core::time::{Date, Time, Timestamp, UtcOffset, Zone};

/// The text an end field takes for a day or break ending at midnight.
const MIDNIGHT_INPUT: &str = "24:00";

/// One time field of the edit form with the stored value it was opened with.
#[derive(Debug, Clone, Default)]
pub(crate) struct EditField {
    pub input: String,
    /// The text first shown; the field is unchanged while `input` equals it.
    shown: String,
    /// The stored value (seconds, offset, 24:00 flag) the field was opened with.
    origin: Option<Stamp<DayEnd>>,
}

/// Which side of a span a field sets: only an end may be 24:00.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldKind {
    Start,
    End,
}

impl EditField {
    /// A field showing a stored value (`HH:MM`, `24:00`), or empty.
    #[must_use]
    pub(crate) fn opened(origin: Option<Stamp<DayEnd>>) -> Self {
        let shown = origin.map_or_else(String::new, |o| o.value.hh_mm());
        Self {
            input: shown.clone(),
            shown,
            origin,
        }
    }

    /// A field with typed text and no stored value.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn typed(text: &str) -> Self {
        Self {
            input: text.to_owned(),
            ..Self::default()
        }
    }

    /// The input still reads as first shown.
    #[must_use]
    pub(crate) fn is_unchanged(&self) -> bool {
        self.input == self.shown
    }

    /// The value this field saves on `date`: the stored value while unchanged,
    /// `None` when empty, otherwise the typed time with its offset in `zone`,
    /// or at `away`, the offset of a day recorded in another time zone.
    /// `"24:00"` is accepted only in an end field.
    ///
    /// # Errors
    /// [`EditError::InvalidTimes`] (labelled by `kind`) for text that is not
    /// a time, [`EditError::SkippedByDst`] for a time a switch skips.
    pub(crate) fn resolve(
        &self,
        kind: FieldKind,
        date: Date,
        zone: &Zone,
        away: Option<UtcOffset>,
    ) -> Result<Option<Stamp<DayEnd>>, EditError> {
        if self.is_unchanged() {
            return Ok(self.origin);
        }
        if self.input.is_empty() {
            return Ok(None);
        }
        // What this field itself was recorded at counts more than the rest of the day.
        let away = match self.origin {
            Some(origin) => foreign_offset(origin, date, zone),
            None => away,
        };
        if kind == FieldKind::End && self.input == MIDNIGHT_INPUT {
            return Ok(Some(Stamp::new(
                DayEnd::Midnight,
                away.or_else(|| midnight_offset(zone, date)),
            )));
        }
        let invalid = || {
            EditError::InvalidTimes(vec![match kind {
                FieldKind::Start => "Invalid start time",
                FieldKind::End => "Invalid end time",
            }])
        };
        let time = Time::parse_hh_mm(&self.input).ok_or_else(invalid)?;
        let offset = away
            .or_else(|| zone.offset_of_wall_time(date, time))
            .ok_or(EditError::SkippedByDst { date, time })?;
        Ok(Some(Stamp::new(DayEnd::At(time), Some(offset))))
    }

    /// [`Self::resolve`] for a start field, which never yields 24:00.
    fn resolve_start(
        &self,
        date: Date,
        zone: &Zone,
        away: Option<UtcOffset>,
    ) -> Result<Option<Stamp<Time>>, EditError> {
        match self.resolve(FieldKind::Start, date, zone, away)? {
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
pub(crate) struct BreakFields {
    pub start: EditField,
    pub end: EditField,
    /// What a later version of the app noted for the stored break.
    pub(super) later: LaterFields,
}

/// The work-day edit form.
#[derive(Debug, Clone, Default)]
pub(crate) struct WorkDayEditState {
    pub edit_mode: bool,
    /// The day the form was opened on. It can change meanwhile, from the tray menu too.
    pub opened: Option<WorkDay>,
    pub start: EditField,
    pub end: EditField,
    pub breaks: Vec<BreakFields>,
}

impl WorkDayEditState {
    /// The form opened on `day`, each field carrying its stored value.
    #[must_use]
    pub(crate) fn open(day: &WorkDay) -> Self {
        Self {
            edit_mode: true,
            opened: Some(day.clone()),
            start: EditField::opened(day.start_stamp().map(start_as_end)),
            end: EditField::opened(day.end_stamp()),
            breaks: day
                .breaks
                .iter()
                .map(|b| BreakFields {
                    start: EditField::opened(Some(start_as_end(b.start_stamp()))),
                    end: EditField::opened(b.end_stamp()),
                    later: b.later.clone(),
                })
                .collect(),
        }
    }
}

/// The offset of a stored value that `zone` does not have there: the value was
/// recorded in another time zone.
fn foreign_offset(stamp: Stamp<DayEnd>, date: Date, zone: &Zone) -> Option<UtcOffset> {
    let stored = stamp.offset?;
    let own = match stamp.value {
        DayEnd::Midnight => midnight_offset(zone, date)?,
        DayEnd::At(_) => zone.offset_at(stamp.instant(date, zone)?),
    };
    (stored != own).then_some(stored)
}

/// The offset for times added to `day` when it was recorded in another time zone.
fn day_foreign_offset(day: &WorkDay, zone: &Zone) -> Option<UtcOffset> {
    let start = day.start_stamp().map(start_as_end);
    let breaks = day
        .breaks
        .iter()
        .flat_map(|b| [Some(start_as_end(b.start_stamp())), b.end_stamp()]);
    [start, day.end_stamp()]
        .into_iter()
        .chain(breaks)
        .flatten()
        .find_map(|stamp| foreign_offset(stamp, day.date, zone))
}

fn start_as_end(stamp: Stamp<Time>) -> Stamp<DayEnd> {
    Stamp::new(DayEnd::At(stamp.value), stamp.offset)
}

/// Why an edit cannot be saved; `Display` is the banner text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EditError {
    InvalidTimes(Vec<&'static str>),
    NoStart,
    EndNotAfterStart,
    InvalidBreaks,
    BreakStartOutsideDay,
    BreakEndAfterDayEnd,
    OpenBreakInEndedDay,
    OverlappingBreaks,
    SkippedByDst { date: Date, time: Time },
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTimes(fields) => write!(f, "{} (use HH:MM)", fields.join(", ")),
            Self::NoStart => f.write_str("Enter a start time, or clear the end and the breaks too"),
            Self::EndNotAfterStart => f.write_str("End time must be after start time"),
            Self::InvalidBreaks => f.write_str("Invalid break times (use HH:MM, start < end)"),
            Self::BreakStartOutsideDay => {
                f.write_str("Each break must start within the work day (start..end)")
            }
            Self::BreakEndAfterDayEnd => {
                f.write_str("Break end time must not exceed the work day end time")
            }
            Self::OpenBreakInEndedDay => {
                f.write_str("The work day has ended: enter an end time for each break")
            }
            Self::OverlappingBreaks => {
                f.write_str("Two breaks overlap: change their times or delete one")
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

/// `day` with the edited times and breaks, the breaks in order of time. Checks
/// run in order: field syntax and DST, end after start, each break, a start
/// for them and the end, breaks within the day, open breaks in an ended day, overlaps; every comparison is
/// between instants on `day.date`. A break time in the same minute as the limit
/// it crosses takes that limit's stored seconds. A zero-length break is dropped.
///
/// # Errors
/// The first [`EditError`] found.
pub(crate) fn apply_edit(
    edit: &WorkDayEditState,
    day: &WorkDay,
    zone: &Zone,
) -> Result<WorkDay, EditError> {
    let date = day.date;
    let away = day_foreign_offset(day, zone);
    let (start, end) = resolve_envelope(edit, date, zone, away)?;
    let start_at = start.and_then(|s| s.instant(date, zone));
    let end_at = end.and_then(|e| e.instant(date, zone));
    if let (Some(s), Some(e)) = (start_at, end_at)
        && e <= s
    {
        return Err(EditError::EndNotAfterStart);
    }

    let mut breaks = Vec::with_capacity(edit.breaks.len());
    for fields in &edit.breaks {
        breaks.extend(resolve_break(fields, date, zone, away)?);
    }
    // Nothing would show them, and they would count again after the next start.
    if start.is_none() && (end.is_some() || !breaks.is_empty()) {
        return Err(EditError::NoStart);
    }

    if let (Some(start), Some(end), Some(ws), Some(we)) = (start, end, start_at, end_at) {
        let (from, to) = ((start_as_end(start), ws), (end, we));
        for b in &mut breaks {
            b.raise_start(from, zone);
            b.lower_to(to, zone);
        }
        breaks.retain(|b| !b.is_empty());
        for b in &breaks {
            if b.start.1 < ws || b.start.1 >= we {
                return Err(EditError::BreakStartOutsideDay);
            }
            if b.end.is_some_and(|(_, be)| be > we) {
                return Err(EditError::BreakEndAfterDayEnd);
            }
        }
    }
    if end.is_some() && breaks.iter().any(|b| b.end.is_none()) {
        return Err(EditError::OpenBreakInEndedDay);
    }

    let mut saved = day.clone();
    saved.set_start(start);
    saved.set_end(end);
    saved.breaks = in_order(breaks, zone)?
        .into_iter()
        .filter_map(EditedBreak::into_break)
        .collect();
    Ok(saved)
}

/// A stored or typed value and its instant.
type Moment = (Stamp<DayEnd>, Timestamp);

/// One break of the form with its instants.
struct EditedBreak {
    start: Moment,
    end: Option<Moment>,
    later: LaterFields,
}

impl EditedBreak {
    fn is_empty(&self) -> bool {
        self.end.is_some_and(|(_, end)| end == self.start.1)
    }

    /// Moves a start just before `limit`, in the same minute, to it.
    fn raise_start(&mut self, limit: Moment, zone: &Zone) {
        if self.start.1 < limit.1 && same_minute(self.start.1, limit.1, zone) {
            self.start = limit;
            // The end may lie in that minute, too.
            self.end = self
                .end
                .map(|end| if end.1 < limit.1 { limit } else { end });
        }
    }

    /// Moves times just after `limit`, in the same minute, to it.
    fn lower_to(&mut self, limit: Moment, zone: &Zone) {
        let lower = |at: Moment| {
            if at.1 > limit.1 && same_minute(at.1, limit.1, zone) {
                limit
            } else {
                at
            }
        };
        // A break that starts at the limit is outside the day unless it is empty there.
        self.end = self.end.map(lower);
        self.start = lower(self.start);
    }

    /// `None` for a start at 24:00, which `resolve_break` never yields.
    fn into_break(self) -> Option<Break> {
        let (start, _) = self.start;
        match start.value {
            DayEnd::At(time) => {
                let end = self.end.map(|(end, _)| end);
                let mut saved = Break::new(Stamp::new(time, start.offset), end);
                saved.later = self.later;
                Some(saved)
            }
            DayEnd::Midnight => None,
        }
    }
}

/// Both read the same in the form.
fn same_minute(a: Timestamp, b: Timestamp, zone: &Zone) -> bool {
    a.seconds_since(b).abs() < 60 && zone.local(a).time().hh_mm() == zone.local(b).time().hh_mm()
}

/// The breaks sorted by start.
///
/// # Errors
/// [`EditError::OverlappingBreaks`] when one starts before the one before it
/// has ended; an open break has no end.
fn in_order(mut breaks: Vec<EditedBreak>, zone: &Zone) -> Result<Vec<EditedBreak>, EditError> {
    breaks.sort_by_key(|b| b.start.1);
    let mut ordered: Vec<EditedBreak> = Vec::with_capacity(breaks.len());
    for mut b in breaks {
        if let Some(previous) = ordered.last() {
            let end = previous.end.ok_or(EditError::OverlappingBreaks)?;
            b.raise_start(end, zone);
            if b.start.1 < end.1 {
                return Err(EditError::OverlappingBreaks);
            }
        }
        if !b.is_empty() {
            ordered.push(b);
        }
    }
    Ok(ordered)
}

/// The resolved start and end of the day.
type Envelope = (Option<Stamp<Time>>, Option<Stamp<DayEnd>>);

/// The start and end fields; invalid fields are reported together, before a
/// time DST skips.
fn resolve_envelope(
    edit: &WorkDayEditState,
    date: Date,
    zone: &Zone,
    away: Option<UtcOffset>,
) -> Result<Envelope, EditError> {
    match (
        edit.start.resolve_start(date, zone, away),
        edit.end.resolve(FieldKind::End, date, zone, away),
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
    away: Option<UtcOffset>,
) -> Result<Option<EditedBreak>, EditError> {
    let as_break_error = |e: EditError| match e {
        EditError::InvalidTimes(_) => EditError::InvalidBreaks,
        other => other,
    };
    let moment = |stamp: Stamp<DayEnd>| {
        let at = stamp.instant(date, zone).ok_or(EditError::InvalidBreaks)?;
        Ok((stamp, at))
    };
    let start = fields
        .start
        .resolve_start(date, zone, away)
        .map_err(as_break_error)?
        .ok_or(EditError::InvalidBreaks)?;
    let start = moment(start_as_end(start))?;
    let end = fields
        .end
        .resolve(FieldKind::End, date, zone, away)
        .map_err(as_break_error)?
        .map(moment)
        .transpose()?;
    match end {
        Some((_, end)) if end == start.1 => Ok(None),
        Some((_, end)) if end < start.1 => {
            if same_minute(start.1, end, zone) {
                Ok(None)
            } else {
                Err(EditError::InvalidBreaks)
            }
        }
        _ => Ok(Some(EditedBreak {
            start,
            end,
            later: fields.later.clone(),
        })),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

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
            opened: None,
            start: EditField::typed(start),
            end: EditField::typed(end),
            breaks: Vec::new(),
        }
    }

    fn typed_break(start: &str, end: &str) -> BreakFields {
        BreakFields {
            start: EditField::typed(start),
            end: EditField::typed(end),
            ..BreakFields::default()
        }
    }

    #[test]
    fn an_end_or_a_break_needs_a_start_and_a_day_can_be_emptied() {
        let day = WorkDay::new(d(2025, 1, 14));
        let save = |edit: &WorkDayEditState| apply_edit(edit, &day, &utc());
        assert_eq!(save(&typed("", "12:00")).unwrap_err(), EditError::NoStart);
        let mut only_break = typed("", "");
        only_break.breaks.push(typed_break("10:00", "11:00"));
        assert_eq!(save(&only_break).unwrap_err(), EditError::NoStart);
        assert!(!save(&typed("", "")).unwrap().is_open());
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

    fn london() -> Zone {
        Zone::named("Europe/London").unwrap()
    }

    /// 08:00:`second` to 18:00 at +01:00, recorded in Zurich on a winter day.
    fn zurich_day(second: u32) -> WorkDay {
        let mut day = WorkDay::new(d(2026, 11, 20));
        let start = Time::new(8, 0, second).unwrap();
        day.set_start(Some(Stamp::new(start, Some(off(1)))));
        day.set_end(Some(Stamp::new(DayEnd::At(t(18, 0)), Some(off(1)))));
        day
    }

    fn hours(day: &WorkDay, zone: &Zone) -> f64 {
        let later = zone.instant(d(2026, 11, 23), t(9, 0), None).unwrap();
        day.worked_hours(later, zone)
    }

    #[test]
    fn a_day_recorded_in_another_zone_keeps_its_offset_when_edited() {
        let day = zurich_day(0);
        let mut edit = WorkDayEditState::open(&day);
        edit.end.input = "17:00".into();
        edit.breaks.push(typed_break("12:00", "12:30"));
        let saved = apply_edit(&edit, &day, &london()).unwrap();
        assert_eq!(saved.end_offset, Some(off(1)));
        assert_eq!(saved.breaks[0].start_offset, Some(off(1)));
        assert_eq!(hours(&saved, &london()), 8.5, "08:00 to 17:00 less 0:30");

        // Typing another text and the first one again changes nothing.
        edit.end.input = "24:00".into();
        let saved = apply_edit(&edit, &day, &london()).unwrap();
        assert_eq!(saved.end_offset, Some(off(1)));
    }

    #[test]
    fn a_time_recorded_here_keeps_the_zone_on_a_travel_day() {
        let mut day = zurich_day(0);
        day.set_end(Some(Stamp::new(DayEnd::At(t(18, 0)), Some(off(0)))));
        let mut edit = WorkDayEditState::open(&day);
        edit.end.input = "17:00".into();
        let saved = apply_edit(&edit, &day, &london()).unwrap();
        assert_eq!(saved.end_offset, Some(off(0)));
        assert_eq!(hours(&saved, &london()), 10.0);
    }

    #[test]
    fn times_in_the_shown_minute_of_a_limit_are_accepted() {
        let mut day = zurich_day(40);
        day.breaks.push(Break::new(
            Stamp::new(Time::new(12, 0, 5).unwrap(), Some(off(1))),
            Some(Stamp::new(
                DayEnd::At(Time::new(12, 30, 20).unwrap()),
                Some(off(1)),
            )),
        ));
        day.breaks.push(Break::new(
            Stamp::new(Time::new(16, 0, 0).unwrap(), Some(off(1))),
            Some(Stamp::new(
                DayEnd::At(Time::new(16, 30, 20).unwrap()),
                Some(off(1)),
            )),
        ));
        let mut edit = WorkDayEditState::open(&day);
        // At the start of the day, right after the first break, and an end at the last break's.
        edit.breaks.push(typed_break("08:00", "08:15"));
        edit.breaks.push(typed_break("12:30", "12:45"));
        edit.end.input = "16:30".into();
        let saved = apply_edit(&edit, &day, &zurich()).unwrap();
        let shown: Vec<_> = saved
            .breaks
            .iter()
            .map(|b| (b.start.hh_mm(), b.end.unwrap().hh_mm()))
            .collect();
        let want = [
            ("08:00", "08:15"),
            ("12:00", "12:30"),
            ("12:30", "12:45"),
            ("16:00", "16:30"),
        ];
        assert_eq!(
            shown,
            want.map(|(start, end)| (start.to_owned(), end.to_owned()))
        );
        assert_eq!(saved.breaks[0].start, saved.start_time.unwrap());
        assert_eq!(saved.breaks[2].start, saved.breaks[1].end.unwrap());
        assert_eq!(saved.breaks[3].end, saved.end_time);
    }

    #[test]
    fn a_break_that_shows_one_minute_twice_is_dropped() {
        let mut day = zurich_day(0);
        day.breaks.push(Break::new(
            Stamp::new(Time::new(12, 0, 42).unwrap(), Some(off(1))),
            Some(Stamp::new(DayEnd::At(t(12, 30)), Some(off(1)))),
        ));
        let mut edit = WorkDayEditState::open(&day);
        edit.breaks[0].end.input = "12:00".into();
        let saved = apply_edit(&edit, &day, &zurich()).unwrap();
        assert!(saved.breaks.is_empty());
    }

    #[test]
    fn overlapping_breaks_and_open_breaks_in_an_ended_day_are_refused() {
        let day = WorkDay::new(d(2026, 11, 20));
        let apply = |end: &str, breaks: &[(&str, &str)]| {
            let mut edit = typed("08:00", end);
            edit.breaks = breaks.iter().map(|(s, e)| typed_break(s, e)).collect();
            apply_edit(&edit, &day, &utc())
        };
        for end in ["17:00", ""] {
            for breaks in [
                [("12:00", "13:00"), ("12:30", "13:30")],
                [("12:30", "13:30"), ("12:00", "13:00")],
                [("12:00", "13:00"), ("12:10", "12:20")],
            ] {
                let err = apply(end, &breaks).unwrap_err();
                assert_eq!(err, EditError::OverlappingBreaks, "{end} {breaks:?}");
            }
        }
        let open = apply("17:00", &[("12:00", "")]).unwrap_err();
        assert_eq!(open, EditError::OpenBreakInEndedDay);
        let open_first = apply("", &[("12:00", ""), ("13:00", "13:10")]).unwrap_err();
        assert_eq!(open_first, EditError::OverlappingBreaks);

        let touching = apply("17:00", &[("12:00", "13:00"), ("13:00", "13:30")]).unwrap();
        assert_eq!(hours(&touching, &utc()), 7.5);
    }

    #[test]
    fn a_forgotten_earlier_break_does_not_end_the_running_one() {
        use easy_harvest_core::state::work_day::WorkPhase;
        let mut day = WorkDay::new(d(2026, 11, 20));
        day.start(t(8, 0), off(0));
        day.start_break(t(12, 0), off(0));
        let mut edit = WorkDayEditState::open(&day);
        edit.breaks.push(typed_break("10:00", "10:15"));
        let saved = apply_edit(&edit, &day, &utc()).unwrap();
        assert_eq!(saved.phase(), WorkPhase::OnBreak);
        assert_eq!(saved.breaks[0].start, t(10, 0));
    }

    /// Whatever moves in the form, a break keeps what a later version of the app noted for it.
    #[test]
    fn an_edit_keeps_what_this_version_does_not_know() {
        let day: WorkDay = serde_json::from_str(
            r#"{"date":"2025-01-14","start_time":"08:00:00","breaks":[
                {"start":"10:00:00","end":"10:15:00","place":"Test Chamber 17"},
                {"start":"12:00:00","end":"12:30:00","place":"Test Chamber 18"}
            ],"end_time":"17:00:00","site":"Enrichment Center"}"#,
        )
        .unwrap();
        let mut edit = WorkDayEditState::open(&day);
        edit.breaks.remove(0);
        edit.breaks[0].start.input = "13:00".into();
        edit.breaks[0].end.input = "13:30".into();
        let saved = serde_json::to_value(apply_edit(&edit, &day, &utc()).unwrap()).unwrap();
        assert_eq!(saved["site"], "Enrichment Center");
        assert_eq!(saved["breaks"][0]["start"], "13:00:00");
        assert_eq!(saved["breaks"][0]["place"], "Test Chamber 18");
    }
}

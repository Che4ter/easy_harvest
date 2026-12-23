//! What the list after a pensum change says: the bookings by group and run of days with their
//! buttons, and what was entered by hand.

use super::{BTreeMap, Date, OvertimeAdjustmentStore, StaleBooking, WorkHours};
use crate::app::person::vacation_text;
use crate::ui::{Decimals, signed};
use easy_harvest_core::holidays::{YearCarryover, swiss_public_holidays};
use easy_harvest_core::pensum::CorrectHours;

/// Bookings that one button corrects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Group {
    /// All whose new hours are certain.
    Sure,
    /// Those that may be right already, with the same booked and correct hours.
    MaybeRight {
        was_full_day: bool,
        booked: String,
        correct: String,
    },
    /// Those with two possible results, which no button corrects.
    FullOrHalf {
        booked: String,
        full_day: String,
        half_day: String,
    },
}

/// Bookings that the user has to decide on, as the list shows them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UnsureGroup {
    pub(crate) reason: String,
    pub(crate) bookings: Vec<String>,
    /// The button that corrects them.
    pub(crate) correct: Option<(String, Group)>,
}

/// What the list of a person shows about their last change.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ListedFollowUp {
    pub(crate) bookings: Vec<String>,
    pub(crate) unsure: Vec<UnsureGroup>,
    /// Adjustments and typed carryovers.
    pub(crate) by_hand: Vec<String>,
    pub(crate) problems: Vec<String>,
    /// What runs now; until it ends there is nothing to press.
    pub(crate) running: Option<&'static str>,
    pub(crate) can_try_again: bool,
    /// The button that corrects the bookings.
    pub(crate) correct: Option<String>,
    /// Why there is no such button although bookings could be corrected.
    pub(crate) hint: Option<&'static str>,
}

/// Neighbouring days with the same text.
struct Run {
    first: Date,
    last: Date,
    /// Booked and correct; `None` where the reason of the group names them.
    hours: Option<(String, String)>,
    is_locked: bool,
}

/// The hours a button gives `booking`; `None` when only the user knows them.
fn new_hours(booking: &StaleBooking) -> Option<f64> {
    match booking.correct {
        CorrectHours::Sure { hours, .. } | CorrectHours::MaybeRight { hours, .. } => Some(hours),
        CorrectHours::FullOrHalf { .. } => None,
    }
}

/// The bookings a button can correct, with their new hours.
pub(super) fn open_bookings(
    bookings: &[StaleBooking],
) -> impl Iterator<Item = (&StaleBooking, f64)> {
    let open = bookings.iter().filter(|booking| !booking.is_locked);
    open.filter_map(|booking| Some((booking, new_hours(booking)?)))
}

/// Both hours with one decimal, or with two when one does not tell them apart.
fn hours_texts(booked: f64, correct: f64) -> (String, String) {
    let short = (format!("{booked:.1} h"), format!("{correct:.1} h"));
    if short.0 == short.1 {
        (format!("{booked:.2} h"), format!("{correct:.2} h"))
    } else {
        short
    }
}

impl Group {
    pub(super) fn of(booking: &StaleBooking) -> Self {
        let booked = booking.booked;
        match booking.correct {
            CorrectHours::Sure { .. } => Self::Sure,
            CorrectHours::MaybeRight {
                was_full_day,
                hours,
            } => {
                let (booked, correct) = hours_texts(booked, hours);
                Self::MaybeRight {
                    was_full_day,
                    booked,
                    correct,
                }
            }
            CorrectHours::FullOrHalf { full_day, half_day } => {
                let (_, half_day) = hours_texts(booked, half_day);
                let (booked, full_day) = hours_texts(booked, full_day);
                Self::FullOrHalf {
                    booked,
                    full_day,
                    half_day,
                }
            }
        }
    }

    /// Why the user has to decide on its `count` bookings.
    fn reason(&self, count: usize) -> Option<String> {
        let is_one = count == 1;
        match self {
            Self::Sure => None,
            Self::MaybeRight {
                was_full_day,
                booked,
                ..
            } => {
                let (full, half) = ("a full day", "half a day");
                let (was, is) = if *was_full_day {
                    (full, half)
                } else {
                    (half, full)
                };
                let only = match (is_one, was_full_day) {
                    (true, _) => format!("it only if it was meant as {was}"),
                    (false, true) => "them only if they were meant as full days".to_owned(),
                    (false, false) => "them only if they were meant as half days".to_owned(),
                };
                Some(format!("{booked}: {was} before, {is} now. Correct {only}."))
            }
            Self::FullOrHalf {
                booked,
                full_day,
                half_day,
            } => {
                let them = if is_one { "it" } else { "them" };
                Some(format!(
                    "{booked}: a full day or half a day before, so {full_day} or {half_day} now. \
                     Correct {them} in Harvest."
                ))
            }
        }
    }

    /// The button that corrects its `count` open bookings.
    fn button(&self, count: usize) -> Option<String> {
        match (self, count) {
            (_, 0) | (Self::FullOrHalf { .. }, _) => None,
            (Self::Sure, 1) => Some("Correct 1 booking in Harvest".to_owned()),
            (Self::Sure, _) => Some(format!("Correct {count} bookings in Harvest")),
            (Self::MaybeRight { correct, .. }, 1) => Some(format!("Correct to {correct}")),
            (Self::MaybeRight { correct, .. }, _) => {
                Some(format!("Correct {count} bookings to {correct}"))
            }
        }
    }
}

impl Run {
    fn of(booking: &StaleBooking) -> Self {
        let hours = match booking.correct {
            CorrectHours::Sure { hours, .. } => Some(hours_texts(booking.booked, hours)),
            _ => None,
        };
        Self {
            first: booking.date,
            last: booking.date,
            hours,
            is_locked: booking.is_locked,
        }
    }

    /// Whether `next` has the same text and no work day lies between the two.
    fn continues_with(&self, next: &Self, hours: &WorkHours) -> bool {
        let is_work_day = |day: Date| hours.target(day, &swiss_public_holidays(day.year())) > 0.0;
        let mut between = std::iter::successors(self.last.add_days(1), |day| day.add_days(1))
            .take_while(|&day| day < next.first);
        self.last < next.first
            && (&self.hours, self.is_locked) == (&next.hours, next.is_locked)
            && !between.any(is_work_day)
    }
}

impl std::fmt::Display for Run {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let is_one_day = self.first == self.last;
        f.write_str(&self.first.swiss())?;
        if !is_one_day {
            write!(f, " to {}", self.last.swiss())?;
        }
        if let Some((booked, correct)) = &self.hours {
            let per_day = if is_one_day { "" } else { " per day" };
            write!(f, ": {booked}{per_day}, now {correct}")?;
        }
        if self.is_locked {
            f.write_str(" (locked in Harvest)")?;
        }
        Ok(())
    }
}

/// One line per run of days in `bookings`, which are sorted by date. Days off do not end a run.
pub(super) fn booking_lines(bookings: &[StaleBooking], hours: &WorkHours) -> Vec<String> {
    let mut runs: Vec<Run> = Vec::new();
    for next in bookings.iter().map(Run::of) {
        match runs.iter_mut().find(|run| run.continues_with(&next, hours)) {
            Some(run) => run.last = next.last,
            None => runs.push(next),
        }
    }
    runs.iter().map(ToString::to_string).collect()
}

/// The adjustments and the typed carryovers from `year` on, with what the user sees elsewhere.
pub(super) fn by_hand_lines(
    year: i32,
    adjustments: &OvertimeAdjustmentStore,
    carryover: &BTreeMap<i32, YearCarryover>,
    hours: &WorkHours,
) -> Vec<String> {
    let adjusted = adjustments.years.range(year..).flat_map(|(_, all)| all);
    let adjusted = adjusted.map(|adjustment| {
        let date = Date::parse_iso(&adjustment.date);
        let date = date.map_or_else(|| adjustment.date.clone(), Date::swiss);
        let (hours, reason) = (adjustment.hours, &adjustment.reason);
        format!(
            "Adjustment of {date}: {}h ({reason})",
            signed(hours, Decimals::Two)
        )
    });
    let typed = carryover.range(year..).filter(|(_, c)| c.is_user_defined);
    let typed = typed.map(|(&into, c)| {
        let vacation = vacation_text(c.vacation_days(into, hours), into, hours);
        let (from, overtime) = (into - 1, signed(c.overtime_hours, Decimals::One));
        format!("Carryover {from} \u{2192} {into}: {vacation} vacation, {overtime}h overtime")
    });
    adjusted.chain(typed).collect()
}

impl ListedFollowUp {
    /// Adds `bookings` in their groups, each with its button.
    pub(super) fn add_bookings(&mut self, bookings: &[StaleBooking], hours: &WorkHours) {
        let mut groups: Vec<(Group, Vec<StaleBooking>)> = vec![(Group::Sure, Vec::new())];
        for booking in bookings {
            let group = Group::of(booking);
            match groups.iter_mut().find(|(other, _)| *other == group) {
                Some((_, bookings)) => bookings.push(booking.clone()),
                None => groups.push((group, vec![booking.clone()])),
            }
        }
        for (group, bookings) in groups {
            let lines = booking_lines(&bookings, hours);
            let button = group.button(open_bookings(&bookings).count());
            if let Some(reason) = group.reason(bookings.len()) {
                self.unsure.push(UnsureGroup {
                    reason,
                    bookings: lines,
                    correct: button.map(|label| (label, group)),
                });
            } else {
                (self.bookings, self.correct) = (lines, button);
            }
        }
    }

    /// Whether there was a button that corrects bookings; there is none any more.
    pub(super) fn take_buttons(&mut self) -> bool {
        let unsure = self.unsure.iter_mut();
        let taken = unsure.filter_map(|group| group.correct.take()).count();
        self.correct.take().is_some() || taken > 0
    }
}

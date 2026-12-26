//! Figures that were taken over from an older version stay when something before them changes. The
//! banner says what does not count in them.

use super::{EasyHarvest, Person, Topic};
use easy_harvest_core::state::employment::{Employment, FigureOrigin};
use easy_harvest_core::time::Date;
use std::ops::RangeInclusive;

/// What the user does about it when the years can be calculated.
const RECALCULATE: &str =
    "\u{201c}Recalculate All\u{201d} in the settings counts it and calculates all years again.";

/// Without a start day nobody knows what the first year began with.
const ENTER: &str = "Enter the right figure in the settings, under Carryover.";

/// A figure of a member cannot be entered.
const ENTER_DAY: &str =
    "Enter the day they started in the settings, then \u{201c}Recalculate All\u{201d} counts it.";

/// A setting of the user that counts for the members too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SharedSetting {
    FullTimeWeek,
    VacationTasks,
}

impl SharedSetting {
    const fn name(self) -> &'static str {
        match self {
            Self::FullTimeWeek => "The new full-time week",
            Self::VacationTasks => "Your change of the vacation tasks",
        }
    }
}

fn way_out(who: Person, known: &Employment) -> &'static str {
    match (known.first_work_day, who) {
        (Some(_), _) => RECALCULATE,
        (None, Person::Own) => ENTER,
        (None, Person::Member(_)) => ENTER_DAY,
    }
}

/// `Chell`, `Chell and Wheatley`, `Chell, Wheatley and GLaDOS`.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [name] => name.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Whether a figure that was taken over is the first one after the start of `known`.
fn starts_with_imported(known: &Employment) -> bool {
    known.imported_after(i32::MIN..=i32::MAX).is_some()
}

impl EasyHarvest {
    /// After an own booking on `date` was created, changed or deleted: the bookings of a past year
    /// are read again.
    pub(super) fn follow_own_booking(&mut self, date: Date) {
        let year = date.year();
        if year < self.now.date().year() {
            self.read_past_years_again(Person::Own);
            self.note_not_counted_from_start(Person::Own, year);
        }
    }

    /// [`Self::note_not_counted`] for something that counts nowhere before the first year.
    pub(super) fn note_not_counted_from_start(&mut self, who: Person, year: i32) {
        let start = self.first_work_day(who).map(Date::year);
        if start.is_none_or(|start| start <= year) {
            self.note_not_counted(who, year..=year);
        }
    }

    /// After a change of `who` that counts in `years`: says which figure does not count it because
    /// it was taken over from an older version. Returns whether there is one. The line names the
    /// first year, unless it is `i32::MIN`: then it counts since the start.
    pub(super) fn note_not_counted(&mut self, who: Person, years: RangeInclusive<i32>) -> bool {
        self.settle_not_counted();
        let year = Some(*years.start()).filter(|&year| year != i32::MIN);
        let Some(known) = self.employment_of(who) else {
            return false;
        };
        let Some(into) = known.imported_after(years) else {
            return false;
        };
        let of_member = match who {
            Person::Own => String::new(),
            Person::Member(_) => format!(" for {}", self.name_of(who)),
        };
        let in_year = year.map_or_default(|year| format!(" in {year}"));
        let line = format!(
            "Your change{of_member}{in_year} is not in the carryover into {into}, which was taken over \
             from an older version. {}",
            way_out(who, &known)
        );
        self.notices.add(Topic::NotCounted { who, into }, line);
        true
    }

    /// After a change of a setting that counts for the user and for members: names those who
    /// have a figure that does not count it.
    pub(super) fn note_shared_not_counted(&mut self, setting: SharedSetting) {
        if let Some(line) = self.shared_not_counted(setting) {
            self.notices.tell(Topic::SharedNotCounted(setting), line);
        }
    }

    /// The line of [`Self::note_shared_not_counted`]; `None` when it names nobody.
    fn shared_not_counted(&self, setting: SharedSetting) -> Option<String> {
        let affected = self.people_with_imported(setting);
        let is_own = affected.iter().any(|(who, _)| *who == Person::Own);
        let members = affected.iter().filter(|(who, _)| *who != Person::Own);
        let names: Vec<_> = members.map(|(who, _)| self.name_of(*who)).collect();
        let whose = match (is_own, names.is_empty()) {
            (false, true) => return None,
            (true, true) => "your carryover".to_owned(),
            (true, false) => format!("your carryover and that of {}", listed(&names)),
            (false, false) => format!("the carryover of {}", listed(&names)),
        };
        let mut ways_out: Vec<&str> = Vec::new();
        for (who, known) in &affected {
            let way = way_out(*who, known);
            if !ways_out.contains(&way) {
                ways_out.push(way);
            }
        }
        Some(format!(
            "{} does not count in {whose} that was taken over from an older version. {}",
            setting.name(),
            ways_out.join(" ")
        ))
    }

    /// The user and the members for whom `setting` counts, as far as they start with a figure that
    /// was taken over.
    fn people_with_imported(&self, setting: SharedSetting) -> Vec<(Person, Employment)> {
        let members = self.team_settings.members.iter();
        let members = members
            .filter(|member| {
                let has_own_tasks = !member.holiday_task_ids.is_empty();
                self.settings.team_lead_mode
                    && !(setting == SharedSetting::VacationTasks && has_own_tasks)
            })
            .map(|member| Person::Member(member.harvest_user_id));
        let known = std::iter::once(Person::Own)
            .chain(members)
            .filter_map(|who| Some((who, self.employment_of(who)?)));
        known
            .filter(|(_, known)| starts_with_imported(known))
            .collect()
    }

    fn name_of(&self, who: Person) -> String {
        match who {
            Person::Own => "you".to_owned(),
            Person::Member(id) => {
                let member = self.team_settings.member(id);
                member.map_or_default(|member| member.display_name.clone())
            }
        }
    }

    /// Removes the lines about figures that are not there any more, and names only those who still
    /// have one.
    pub(super) fn settle_not_counted(&mut self) {
        if !self.has_usable_history() {
            return;
        }
        let mut settled = Vec::new();
        for topic in self.notices.topics() {
            let is_settled = match topic {
                Topic::NotCounted { who, into } => {
                    let known = self.employment_of(who);
                    let figure = known.and_then(|known| known.figures.get(&into).copied());
                    let is_there = figure.is_some_and(|f| f.origin == FigureOrigin::Imported);
                    !is_there
                }
                Topic::SharedNotCounted(setting) => {
                    let line = self.shared_not_counted(setting);
                    if let Some(line) = &line {
                        self.notices.reword(topic, line);
                    }
                    line.is_none()
                }
                _ => false,
            };
            if is_settled {
                settled.push(topic);
            }
        }
        self.notices.remove_where(|topic| settled.contains(&topic));
    }
}

//! The fields older versions read, `work_percentage` and the carryover in hours: they get a copy of
//! what the pensum history says, and a pensum that an older version wrote there is noticed. All of
//! this can go once no older version is in use.

use std::collections::{BTreeMap, HashSet};

use super::{EasyHarvest, Person, is_same, old_percentage};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Percentage, WorkHours};
use easy_harvest_core::state::pensum_history::{ComputedCarryover, PersonPensum};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::time::Date;

/// Which of the files that hold the old fields have to be saved.
#[derive(Debug, Default)]
pub(in crate::app) struct OldFieldsChanged {
    pub(in crate::app) settings: bool,
    pub(in crate::app) team: bool,
}

/// The percentage in the old field `share` when neither this app nor one that has not caught up
/// with the latest change wrote it.
pub(super) fn changed_outside(
    person: &PersonPensum,
    share: f64,
    today: Date,
) -> Option<Percentage> {
    let old = old_percentage(share);
    let pensum = &person.pensum;
    let latest = pensum.changes.range(..=today).next_back();
    let before_latest = latest.and_then(|(from, _)| from.add_days(-1));
    let is_ours = [
        Some(person.mirrored),
        Some(pensum.at(today)),
        before_latest.map(|date| pensum.at(date)),
    ]
    .into_iter()
    .flatten()
    .any(|ours| is_same(ours.share(), old.share()));
    (!is_ours).then_some(old)
}

/// The person's old percentage field; `None` for a member who does not exist.
pub(super) fn old_share<'a>(
    who: Person,
    settings: &'a mut Settings,
    team: &'a mut TeamSettings,
) -> Option<&'a mut f64> {
    match who {
        Person::Own => Some(&mut settings.work_percentage),
        Person::Member(id) => Some(&mut team.member_mut(id)?.work_percentage),
    }
}

/// Makes the old carryover field hold the typed entries, a copy of every computed one, and the
/// zero of the first work year. Any other entry was calculated by an older version with today's
/// pensum and goes. An entry that already means the same stays as it is. Returns whether
/// anything changed.
fn copy_carryover(
    person: &PersonPensum,
    weekly: f64,
    first_work_day: Option<Date>,
    old: &mut BTreeMap<i32, YearCarryover>,
) -> bool {
    let hours = WorkHours {
        weekly,
        pensum: person.pensum.clone(),
    };
    let mut computed = person.carryover.clone();
    if let Some(first) = first_work_day {
        computed.entry(first.year()).or_insert(ComputedCarryover {
            vacation_days: 0.0,
            overtime_hours: 0.0,
            adopted: false,
            vacation_days_per_year: None,
            stale: false,
            calculated_with: None,
        });
    }
    let before = old.len();
    old.retain(|year, entry| entry.is_user_defined || computed.contains_key(year));
    let mut changed = old.len() != before;
    for (year, computed) in computed {
        let is_kept = old.get(&year).is_some_and(|entry| {
            entry.is_user_defined
                || (is_same(entry.vacation_days(year, &hours), computed.vacation_days)
                    && is_same(entry.overtime_hours, computed.overtime_hours))
        });
        if !is_kept {
            old.insert(year, YearCarryover::of_computed(year, &computed, &hours));
            changed = true;
        }
    }
    changed
}

impl EasyHarvest {
    /// The pensum an older version wrote into the old field, until the user has dealt with it.
    pub(crate) fn pensum_changed_outside(&self, who: Person) -> Option<Percentage> {
        changed_outside(
            self.person_pensum(who)?,
            self.old_field(who)?,
            self.now.date(),
        )
    }

    /// The old percentage field of `who`; `None` while it is not known.
    pub(super) fn old_field(&self, who: Person) -> Option<f64> {
        match who {
            Person::Own if self.pensum.settings_known => Some(self.settings.work_percentage),
            Person::Own => None,
            Person::Member(id) => Some(self.team_settings.member(id)?.work_percentage),
        }
    }

    /// Makes the old percentage field hold today's pensum, in memory.
    pub(super) fn copy_percentage(&mut self, who: Person) {
        let Some(in_force) = self
            .person_pensum(who)
            .map(|p| p.pensum.at(self.now.date()))
        else {
            return;
        };
        let Some(share) = old_share(who, &mut self.settings, &mut self.team_settings) else {
            return;
        };
        if is_same(old_percentage(*share).share(), in_force.share()) {
            return;
        }
        *share = in_force.share();
        if who != Person::Own || self.pensum.settings_known {
            self.mark_old_fields_unsaved(who);
        }
    }

    /// Copies the computed carryover into the fields older versions read, in hours and in memory,
    /// and notes since when the history has a file. Returns which files have to be saved for
    /// this and for the percentages.
    pub(in crate::app) fn update_old_fields(&mut self) -> OldFieldsChanged {
        // Those whose results wait to be calculated again: an older version may have corrected the
        // field.
        let members = self.team_settings.members.iter();
        let waiting: HashSet<_> = members
            .map(|member| Person::Member(member.harvest_user_id))
            .chain([Person::Own])
            .filter(|&who| self.is_outdated_in_memory(who))
            .collect();
        let Ok(history) = &self.pensum.history else {
            return OldFieldsChanged::default();
        };
        let is_known = self.pensum.settings_known;
        let settings = &mut self.settings;
        let weekly = settings.total_weekly_hours;
        let unsaved = &mut self.pensum.unsaved;
        if self.pensum.in_file && settings.pensum_history_since.is_none() {
            settings.pensum_history_since = Some(self.now.date());
            unsaved.settings |= is_known;
        }
        if let Some(own) = &history.own
            && !waiting.contains(&Person::Own)
        {
            let start = settings.first_work_day;
            let is_changed = copy_carryover(own, weekly, start, &mut settings.carryover);
            unsaved.settings |= is_changed && is_known;
        }
        // Without the real full-time week the hours of a member's days are not known.
        let members = self.team_settings.members.iter_mut().filter(|_| is_known);
        for member in members {
            let id = member.harvest_user_id;
            if let Some(person) = history.members.get(&id)
                && !waiting.contains(&Person::Member(id))
            {
                let start = member.first_work_day;
                unsaved.team |= copy_carryover(person, weekly, start, &mut member.carryover);
            }
        }
        std::mem::take(unsaved)
    }

    /// Has the file with the old fields of `who` saved by the next
    /// [`Self::copy_pensum_to_old_fields`], for a change that is not a copy.
    pub(in crate::app) fn mark_old_fields_unsaved(&mut self, who: Person) {
        match who {
            Person::Own => self.pensum.unsaved.settings = true,
            Person::Member(_) => self.pensum.unsaved.team = true,
        }
    }

    /// [`Self::update_old_fields`], and saves the files that changed.
    pub(in crate::app) fn copy_pensum_to_old_fields(&mut self) {
        self.save_old_fields();
    }

    /// [`Self::copy_pensum_to_old_fields`] after a change of `who` in the file with their old
    /// fields. Returns whether that file was saved.
    pub(in crate::app) fn save_old_fields_of(&mut self, who: Person) -> bool {
        self.mark_old_fields_unsaved(who);
        let not_saved = self.save_old_fields();
        match who {
            Person::Own => !not_saved.settings,
            Person::Member(_) => !not_saved.team,
        }
    }

    /// Returns the files that could not be saved.
    fn save_old_fields(&mut self) -> OldFieldsChanged {
        let changed = self.update_old_fields();
        OldFieldsChanged {
            settings: changed.settings && !self.save_settings_or_warn(),
            team: changed.team && !self.save_team_or_warn(),
        }
    }

    /// The history stays right, so the old field gets its pensum back. The question stays until
    /// that is saved.
    pub(super) fn ignore_outside(&mut self, who: Person) {
        if self.pensum_changed_outside(who).is_none() || !self.is_still_in_team_or_warn(who) {
            return;
        }
        let share = self.pensum_today(who).share();
        let is_saved = match who {
            Person::Own => {
                self.change_settings_or_warn(|settings| settings.work_percentage = share)
            }
            Person::Member(id) => self.change_member(id, |member| member.work_percentage = share),
        };
        if is_saved {
            self.bring_pensum_up_to_date(|_, _| {});
        }
    }
}

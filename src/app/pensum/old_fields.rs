//! The field `work_percentage`, which older versions read: it gets a copy of what the pensum history
//! says, and a pensum that an older version wrote there is noticed. All of this can go once no older
//! version is in use.

use super::{EasyHarvest, Person, is_same, old_percentage};
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::state::pensum_history::PersonPensum;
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

    /// Notes since when the history has a file. Returns which files have to be saved for this and
    /// for the percentages.
    pub(in crate::app) fn update_old_fields(&mut self) -> OldFieldsChanged {
        if !self.has_usable_history() {
            return OldFieldsChanged::default();
        }
        if self.pensum.in_file && self.settings.pensum_history_since.is_none() {
            self.settings.pensum_history_since = Some(self.now.date());
            self.pensum.unsaved.settings |= self.pensum.settings_known;
        }
        std::mem::take(&mut self.pensum.unsaved)
    }

    /// Has the file with the old fields of `who` saved by the next
    /// [`Self::copy_pensum_to_old_fields`].
    pub(super) fn mark_old_fields_unsaved(&mut self, who: Person) {
        match who {
            Person::Own => self.pensum.unsaved.settings = true,
            Person::Member(_) => self.pensum.unsaved.team = true,
        }
    }

    /// [`Self::update_old_fields`], and saves the files that changed.
    pub(in crate::app) fn copy_pensum_to_old_fields(&mut self) {
        let changed = self.update_old_fields();
        if changed.settings
            && let Err(e) = self.save_settings()
        {
            self.warn_settings_not_saved(&e);
        }
        if changed.team {
            self.save_team_or_warn();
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
            self.bring_pensum_up_to_date();
        }
    }
}

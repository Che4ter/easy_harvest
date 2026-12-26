//! What a test knows of the user and the members, without a form.

use super::super::pensum::tests::FACTS;
use super::super::pensum::{Changer, entry_mut, import_missing};
use super::super::{EasyHarvest, Person, Topic};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::state::employment::{DaysPerYear, Employment, Employments, OldPerson};
use easy_harvest_store::StoreError;
use std::collections::BTreeMap;
use std::path::Path;

/// The facts in the file of the folder `dir`.
pub(in crate::app) fn facts_in(dir: &Path) -> Employments {
    let text = std::fs::read_to_string(dir.join(FACTS)).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// What the file of the folder `dir` says about the user.
pub(in crate::app) fn own_in(dir: &Path) -> Employment {
    facts_in(dir).own.unwrap()
}

impl EasyHarvest {
    /// Everybody who has no entry gets one from the old fields in memory.
    pub(in crate::app) fn know_everybody(&mut self) {
        if let Ok(facts) = &mut self.pensum.facts {
            import_missing(facts, &self.settings, &self.team_settings);
        }
    }

    /// Everybody is known again as an older version had them.
    pub(in crate::app) fn import_again(&mut self) {
        let facts = self.pensum.facts.as_mut().unwrap();
        **facts = Employments::default();
        self.know_everybody();
    }

    pub(in crate::app) fn known_mut(&mut self, who: Person) -> &mut Employment {
        self.know_everybody();
        entry_mut(self.pensum.facts.as_mut().unwrap(), who).unwrap()
    }

    pub(in crate::app) fn own_mut(&mut self) -> &mut Employment {
        self.known_mut(Person::Own)
    }

    /// The facts of the member at this place of the team.
    pub(in crate::app) fn member_facts(&mut self, place: usize) -> &mut Employment {
        let id = self.team_settings.members[place].harvest_user_id;
        self.known_mut(Person::Member(id))
    }

    /// `who` works this share of a full-time week, always.
    pub(in crate::app) fn set_share(&mut self, who: Person, share: f64) {
        self.known_mut(who).pensum = Pensum::constant(Percentage::new(share).unwrap());
    }

    pub(in crate::app) fn set_days(&mut self, who: Person, days: u32) {
        self.known_mut(who).vacation_days_per_year = DaysPerYear::constant(days);
    }

    /// `who` has the figure that an `entry` of an older version becomes.
    pub(in crate::app) fn put_old_figure(&mut self, who: Person, year: i32, entry: YearCarryover) {
        let mut old = self.settings.clone();
        let start = easy_harvest_core::time::Date::new(year, 1, 1).unwrap();
        old.old_work_percentage = self.known_mut(who).pensum.at(start).share();
        old.old_first_work_day = None;
        old.old_carryover = BTreeMap::from([(year, entry)]);
        let imported = Employment::imported(&OldPerson::user(&old));
        self.known_mut(who).figures.extend(imported.figures);
    }

    /// Writes what is known in memory into the file, after `edit`.
    pub(in crate::app) fn write_facts_with(
        &mut self,
        edit: impl FnOnce(&mut Employments),
    ) -> Result<(), StoreError> {
        self.know_everybody();
        let facts = self.pensum.facts.as_mut().unwrap();
        edit(facts);
        facts.save(&self.settings.data_dir)?;
        self.pensum.is_new_file = true;
        self.take_over_facts().unwrap();
        self.follow_older_version();
        Ok(())
    }

    pub(in crate::app) fn write_facts(&mut self) {
        self.write_facts_with(|_| {}).unwrap();
    }

    /// Saves all facts of `who` at once. Returns whether that went well.
    pub(in crate::app) fn store_known(&mut self, who: Person, known: &Employment) -> bool {
        self.change_facts_or_warn(who, |now| now.clone_from(known))
    }

    /// The pensum of `who` today, which has to be known.
    pub(in crate::app) fn known_pensum(&self, who: Person) -> Percentage {
        self.pensum_today(who).unwrap()
    }

    /// The hours of `who`, which have to be known.
    pub(in crate::app) fn known_hours(&self, who: Person) -> WorkHours {
        self.work_hours(who).unwrap()
    }

    /// The target of the shown day, which has to be known.
    pub(in crate::app) fn target(&self) -> f64 {
        self.cached_expected_hours.unwrap()
    }

    pub(in crate::app) fn save_team_or_warn(&mut self) -> bool {
        let line = (Topic::TeamSettings, "Failed to save team settings");
        self.change_team(Changer::App, line, |_| {})
    }
}

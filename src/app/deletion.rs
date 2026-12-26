//! The question before an entry of a file in the data folder is deleted names it by a number, a
//! date or a year, which another computer may have given to something else meanwhile. So the entry
//! is deleted only while it is as it was when the question was asked.

use super::adjustments::refresh_of;
use super::pensum::entry as pensum_entry;
use super::{
    AdjustmentMsg, EasyHarvest, ExtraVacationMsg, ListEntry, Message, PensumMsg, Person,
    ProjectTrackingMsg, SettingsMsg, Task, TeamMsg,
};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::PensumHistory;
use easy_harvest_core::state::project_budgets::ProjectBudgetStore;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_store::settings;

impl Message {
    /// What this message deletes in a file of the data folder under such a name.
    pub(super) const fn deletes(&self) -> Option<(Person, ListEntry)> {
        Some(match *self {
            Self::Adjustment(who, AdjustmentMsg::Delete(id)) => (who, ListEntry::Adjustment(id)),
            Self::Pensum(PensumMsg::Delete(who, date)) => (who, ListEntry::PensumChange(date)),
            Self::ExtraVacation(ExtraVacationMsg::Delete(who, id)) => {
                (who, ListEntry::ExtraVacation(id))
            }
            Self::Settings(SettingsMsg::CarryoverDelete(year)) => {
                (Person::Own, ListEntry::Carryover(year))
            }
            Self::Team(TeamMsg::CarryoverDelete(id, year)) => {
                (Person::Member(id), ListEntry::Carryover(year))
            }
            Self::ProjectTracking(ProjectTrackingMsg::DeleteBudget(id)) => {
                (Person::Own, ListEntry::Budget(id))
            }
            _ => return None,
        })
    }
}

/// The stores the entries are in.
struct Lists<'a> {
    own: &'a OvertimeAdjustmentStore,
    team: &'a TeamSettings,
    settings: &'a Settings,
    history: &'a PensumHistory,
    budgets: &'a ProjectBudgetStore,
}

impl EasyHarvest {
    /// What `entry` of `who` says now; `None` when it is not there, and for a list that is not
    /// compared: Harvest's numbers stay, and the question about a template's place closes when the
    /// templates change.
    pub(super) fn as_listed(&self, who: Person, entry: ListEntry) -> Option<String> {
        let lists = Lists {
            own: &self.overtime_adjustments,
            team: &self.team_settings,
            settings: &self.settings,
            history: &self.history_now(),
            budgets: &self.project_tracking.budgets,
        };
        self.said_in(&lists, who, entry)
    }

    /// [`Self::as_listed`] with the files as they are now. Nothing is taken over.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as every load of a changed store. All
    /// five files are read, so that [`Self::said_in`] alone says where an entry is.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a file that cannot be read says nothing new; the save will report it"
    )]
    fn as_in_files(&self, who: Person, entry: ListEntry) -> Option<String> {
        let dir = &self.settings.data_dir;
        let mut own = self.overtime_adjustments.clone();
        let mut team = self.team_settings.clone();
        let mut budgets = self.project_tracking.budgets.clone();
        let mut settings = self.settings.clone();
        let _ = own.take_over(dir);
        let _ = team.take_over(dir);
        let _ = budgets.take_over(dir);
        let _ = settings::take_over(&mut settings, &mut self.settings_seen.clone());
        let history = self.history_in_file();
        let lists = Lists {
            own: &own,
            team: &team,
            settings: &settings,
            history: &history,
            budgets: &budgets,
        };
        self.said_in(&lists, who, entry)
    }

    /// The `Debug` text is what is compared, so a type whose `Debug` hides its content cannot be
    /// an entry here.
    fn said_in(&self, lists: &Lists<'_>, who: Person, entry: ListEntry) -> Option<String> {
        let member = |id| lists.team.member(id);
        let person = || pensum_entry(lists.history, who);
        match entry {
            ListEntry::Adjustment(id) => {
                let all = match who {
                    Person::Own => lists.own,
                    Person::Member(id) => &member(id)?.overtime_adjustments,
                };
                // Should two entries have this number, the one in the list is meant.
                let find = |year| all.adjustments_for(year).iter().find(|one| one.id == id);
                let found = find(self.adjusted_year(who)).or_else(|| find(all.year_of(id)?));
                found.map(|one| format!("{one:?}"))
            }
            ListEntry::PensumChange(date) => {
                let change = person()?.pensum.changes.get(&date);
                change.map(|change| format!("{change:?}"))
            }
            ListEntry::ExtraVacation(id) => {
                let list = &person()?.extra_vacation;
                let year = list.year_of(id)?;
                let found = list.of_year(year).iter().find(|one| one.id == id);
                found.map(|one| format!("{year} {one:?}"))
            }
            ListEntry::Carryover(year) => {
                let list = match who {
                    Person::Own => &lists.settings.carryover,
                    Person::Member(id) => &member(id)?.carryover,
                };
                // The vacation days are typed into the history, which arrives on its own.
                let days = person().and_then(|person| person.typed_vacation.get(&year));
                list.get(&year).map(|one| format!("{one:?} {days:?}"))
            }
            ListEntry::Budget(id) => {
                let list = lists.budgets.budgets_for(self.project_tracking.year);
                let found = list.iter().find(|budget| budget.id == id);
                found.map(|budget| format!("{budget:?}"))
            }
            ListEntry::DayEntry(_)
            | ListEntry::Booking(_)
            | ListEntry::Template(_)
            | ListEntry::Member
            | ListEntry::MissingHistory => None,
        }
    }

    /// Deletes what `message` names, unless another computer has changed it since it was asked
    /// about: then the question closes, nothing is deleted, and the list is shown as it is now.
    pub(super) fn delete_as_asked(
        &mut self,
        (who, entry): (Person, ListEntry),
        message: Message,
    ) -> Task<Message> {
        let asked = self.pensum.asked.as_ref();
        let asked = asked.filter(|(of, about, _)| (*of, *about) == (who, entry));
        // Only what was asked about can have become something else.
        let Some(then) = asked.map(|(.., then)| then.clone()) else {
            return self.dispatch(message);
        };
        if !self.is_still_in_team_or_warn(who) {
            return Task::none();
        }
        if then == self.as_in_files(who, entry) {
            return self.dispatch(message);
        }
        self.close_delete_question(who, entry);
        let read = self.follow_other_computers_on_page();
        // Also while the history cannot be taken over, which ends the line above early.
        self.take_over_settings();
        let dir = &self.settings.data_dir;
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a file that cannot be read says nothing new; the save will report it"
        )]
        let _ = self.project_tracking.budgets.take_over(dir);
        self.recompute_project_tracking_summaries();
        // The adjustments are in no file whose changes load the figures again.
        let figures = if matches!(entry, ListEntry::Adjustment(_)) {
            Task::done(refresh_of(who))
        } else {
            Task::none()
        };
        Task::batch([read, figures])
    }
}

//! Members who are in the team here and were removed on another computer: a change saved for them
//! would bring them back.

use super::{EasyHarvest, Message, Person, Task};
use crate::app::AccountRequest;
use crate::app::Topic;
use crate::app::pensum::Changer;
use easy_harvest_core::state::team::TeamSettings;

fn member_names(team: &TeamSettings) -> Vec<(i64, String)> {
    let members = team.members.iter();
    members
        .map(|m| (m.harvest_user_id, m.display_name.clone()))
        .collect()
}

impl EasyHarvest {
    /// Whether `who` is in the team file too. Asked before a change of theirs is made, because a
    /// changed member stays in the file at the next save.
    pub(in crate::app) fn is_still_in_team(&mut self, who: Person) -> bool {
        let Person::Member(id) = who else {
            return true;
        };
        self.take_over_team();
        self.team_settings.member(id).is_some()
    }

    /// [`Self::is_still_in_team`] for a change the user makes: the banner says why it is dropped.
    pub(in crate::app) fn is_still_in_team_or_warn(&mut self, who: Person) -> bool {
        let name = match who {
            Person::Own => None,
            Person::Member(id) => self.team_settings.member(id),
        }
        .map(|member| member.display_name.clone());
        let is_in_team = self.is_still_in_team(who);
        if let Some(name) = name.filter(|_| !is_in_team) {
            self.warn_member_removed(&name);
        }
        is_in_team
    }

    fn warn_member_removed(&mut self, name: &str) {
        let line =
            format!("{name} was removed on another computer, so nothing was changed for them.");
        self.notices.add(Topic::MemberRemoved, line);
    }

    /// Takes over what other computers wrote into the team file. Returns whether it could be read.
    pub(in crate::app) fn take_over_team(&mut self) -> bool {
        let before = member_names(&self.team_settings);
        let read = self.team_settings.take_over(&self.settings.data_dir);
        if let Err(e) = &read {
            // Without a team there is no file.
            tracing::debug!(error = %e, "the team file was not taken over");
        }
        self.follow_other_members(&before);
        self.reread_history_if_changed_outside();
        read.is_ok()
    }

    /// [`Self::change_store`] for the team, which also takes over what other computers wrote.
    pub(super) fn change_team(
        &mut self,
        whose: Changer,
        line: (Topic, &str),
        change: impl FnOnce(&mut TeamSettings),
    ) -> bool {
        let mut known = Vec::new();
        let is_saved = self.change_store(
            whose,
            |app| &mut app.team_settings,
            line,
            |team| {
                change(team);
                known = member_names(team);
            },
        );
        if is_saved {
            self.follow_other_members(&known);
        }
        is_saved
    }

    /// Follows the team of another computer since it was `before`. Lets go of everyone who is not
    /// in it any more, also in the history: this computer may have written their entry back. When
    /// its file cannot be read now, the next look at the team does that. The entries of the
    /// Projects page do not have the hours of someone who is new.
    fn follow_other_members(&mut self, before: &[(i64, String)]) {
        let was_there = |id| before.iter().any(|&(known, _)| known == id);
        if self
            .team_settings
            .members
            .iter()
            .any(|m| !was_there(m.harvest_user_id))
        {
            self.drop_entries_of_old_team();
        }
        for &(id, ref name) in before {
            if self.team_settings.member(id).is_some() {
                continue;
            }
            if self.forget_member(id) {
                self.warn_member_removed(name);
            }
            self.pensum.gone.insert(id);
        }
        if !self.pensum.gone.is_empty() && self.take_over_history().is_ok() {
            self.remove_entries_of([]);
        }
    }

    /// Removes what is open, shown or on its way for member `id`. Returns whether something was
    /// being entered for them.
    pub(super) fn forget_member(&mut self, id: i64) -> bool {
        let who = Person::Member(id);
        self.notices.remove(Topic::MemberRemoval(id));
        self.team.stats.remove(&id);
        self.account_requests.reads.stop(AccountRequest::Member(id));
        let first_day = AccountRequest::FirstWorkDay(id);
        self.account_requests.reads.stop(first_day);
        self.forget_past_years_of(who);
        self.pensum.follow_ups.remove(&who);
        self.settle_not_counted();
        self.drop_entries_of_old_team();
        let open = [
            self.adjustment_forms.remove(&who).is_some(),
            self.team.first_work_day_inputs.remove(&id).is_some(),
            self.close_pensum_edit_of(who),
        ];
        open.contains(&true)
    }

    /// Goes back to the user's own data when the viewed member was removed on another computer.
    /// Any message can find that out.
    pub(in crate::app) fn leave_removed_member(&mut self) -> Task<Message> {
        let viewed = self.impersonating;
        if viewed.is_none_or(|id| self.team_settings.member(id).is_some()) {
            return Task::none();
        }
        // The lines stay: they say why the member is not shown any more.
        self.say_closed_lines_again();
        self.load_data_of(None)
    }
}

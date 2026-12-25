//! The manual overtime adjustments of the user, on the Overtime page, and of the members of the
//! team, on their cards.

use super::{EasyHarvest, Message, Person, Task};

#[cfg(test)]
mod tests;

/// What happens in the list of one person; [`Message::Adjustment`] says whose it is.
#[derive(Clone)]
pub(crate) enum AdjustmentMsg {
    Open,
    Cancel,
    DateChanged(String),
    HoursChanged(String),
    ReasonChanged(String),
    Save,
    /// Delete the entry with this id.
    Delete(u64),
}

/// Prints no message: many hold what the user types about a person.
impl std::fmt::Debug for AdjustmentMsg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdjustmentMsg").finish_non_exhaustive()
    }
}

impl EasyHarvest {
    pub(super) fn update_adjustment(&mut self, who: Person, msg: AdjustmentMsg) -> Task<Message> {
        match (who, msg) {
            (Person::Own, AdjustmentMsg::Open) => self.on_stats_show_adj_form(),
            (Person::Own, AdjustmentMsg::Cancel) => self.on_stats_hide_adj_form(),
            (Person::Own, AdjustmentMsg::DateChanged(v)) => self.on_stats_adj_date_changed(v),
            (Person::Own, AdjustmentMsg::HoursChanged(v)) => self.on_stats_adj_hours_changed(v),
            (Person::Own, AdjustmentMsg::ReasonChanged(v)) => self.on_stats_adj_reason_changed(v),
            (Person::Own, AdjustmentMsg::Save) => self.on_stats_adj_submit(),
            (Person::Own, AdjustmentMsg::Delete(id)) => self.on_stats_adj_delete(id),
            (Person::Member(who), AdjustmentMsg::Open) => self.on_team_adj_show_form(who),
            (Person::Member(who), AdjustmentMsg::Cancel) => self.on_team_adj_hide_form(who),
            (Person::Member(who), AdjustmentMsg::DateChanged(v)) => {
                self.on_team_adj_date_changed(who, v)
            }
            (Person::Member(who), AdjustmentMsg::HoursChanged(v)) => {
                self.on_team_adj_hours_changed(who, v)
            }
            (Person::Member(who), AdjustmentMsg::ReasonChanged(v)) => {
                self.on_team_adj_reason_changed(who, v)
            }
            (Person::Member(who), AdjustmentMsg::Save) => self.on_team_adj_submit(who),
            (Person::Member(who), AdjustmentMsg::Delete(id)) => self.on_team_adj_delete(who, id),
        }
    }
}

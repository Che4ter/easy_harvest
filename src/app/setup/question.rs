//! People who use the app already: a bar asks those without a start day for it, and a button
//! beside the text about years without bookings lets the others count from a later year. Both open
//! the last two pages of the setup, and nothing is saved before their last button.

use super::{SetupReason, SetupStep, Since, StartForm};
use crate::app::carryover_form::BroughtAlong;
use crate::app::{EasyHarvest, Message, Page, Person, Task};
use easy_harvest_core::state::cache::CacheOwner;
use easy_harvest_core::state::pensum_history::{Carried, PersonPensum};
use easy_harvest_core::time::Date;

/// Whose carryovers the app has.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::app) enum FiguresOf {
    /// Those of the user.
    #[default]
    User,
    /// Those of somebody else, who can come back.
    Another(Owner),
    /// Nobody can tell: the user has logged out, or no file says who used the app.
    Unknown(Owner),
}

/// Who the carryovers belong to, as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct Owner {
    /// Empty when it is not known.
    account_id: String,
    user_id: Option<i64>,
}

impl FiguresOf {
    fn seen_by(owner: Owner, user: &CacheOwner) -> Self {
        let is_other_account = !owner.account_id.is_empty() && owner.account_id != user.account_id;
        match owner.user_id {
            _ if is_other_account => Self::Another(owner),
            None => Self::Unknown(owner),
            Some(id) if id == user.user_id => Self::User,
            Some(_) => Self::Another(owner),
        }
    }
}

/// Whether it is more than two zeros.
pub(super) fn is_something(carried: Carried) -> bool {
    carried.overtime_hours != 0.0 || carried.vacation_days != 0.0
}

impl EasyHarvest {
    /// Whether the pages can be opened: the user's own data is shown, and it is known what they
    /// would change.
    fn can_open_question(&self) -> bool {
        self.setup_step().is_none() && self.impersonating.is_none() && self.can_change_carryover()
    }

    /// Whether the bar about a missing start day is shown.
    pub(crate) fn asks_for_start(&self) -> bool {
        self.settings.first_work_day.is_none()
            && !self.setup.is_question_closed
            && self.can_open_question()
    }

    /// The year to count from instead of the empty ones, for the button beside their text.
    pub(crate) fn year_to_count_from(&self) -> Option<i32> {
        let years = self.empty_years_of(Person::Own)?;
        self.can_open_question().then_some(years.end() + 1)
    }

    /// Whether the pages are open for somebody who uses the app already and is logged in.
    pub(crate) fn is_start_question(&self) -> bool {
        self.setup.reason == SetupReason::StartDay
    }

    /// The year the start day is asked for: the one something is carried into, this one or the one
    /// before, otherwise the one in which a version that notes it ran for the first time.
    pub(super) fn start_year_to_ask(&self) -> i32 {
        let this = self.now.date().year();
        let is_typed = |year| {
            let entry = self.settings.carryover.get(&year);
            entry.is_some_and(|entry| entry.is_user_defined)
        };
        let computed = self.person_pensum(Person::Own);
        let is_computed =
            |year| computed.is_some_and(|own: &PersonPensum| own.carryover.contains_key(&year));
        let known = [this, this - 1].into_iter();
        let mut known = known.filter(|&year| is_typed(year) || is_computed(year));
        let first = self.settings.midnight_split_since.map(Date::year);
        let first = first.map_or(this, |first| first.min(this));
        known.next().unwrap_or(first)
    }

    /// Whether its pages are open, where something may be typed that is not saved yet.
    pub(in crate::app) fn is_question_open(&self) -> bool {
        self.setup.step.is_some() && self.is_start_question()
    }

    pub(super) fn answer_start(&mut self) {
        if self.asks_for_start() {
            let year = self.start_year_to_ask();
            self.open_question(StartForm::with_known(year, self.known_into(year)));
        }
    }

    pub(super) fn count_from(&mut self, year: i32) {
        if self.year_to_count_from() == Some(year) {
            self.open_question(StartForm {
                year,
                since: Since::Before,
                ..StartForm::default()
            });
        }
    }

    /// Whose figures the app has once `user` is connected, asked before that. `cached` is whose
    /// projects are in the cache. The setup of a folder says it at its end.
    pub(in crate::app) fn figures_for(
        &self,
        user: &CacheOwner,
        cached: Option<&CacheOwner>,
    ) -> FiguresOf {
        let owner = match &self.setup.figures_of {
            FiguresOf::Another(owner) | FiguresOf::Unknown(owner) => owner.clone(),
            FiguresOf::User => {
                let account_id = self.settings.account_id.clone();
                let is_in_use = !account_id.is_empty() && account_id == self.account_id_in_use();
                let user_id = self.harvest_user_id.filter(|_| is_in_use);
                let cached = cached.filter(|cached| cached.account_id == account_id);
                Owner {
                    user_id: user_id.or(cached.map(|cached| cached.user_id)),
                    account_id,
                }
            }
        };
        FiguresOf::seen_by(owner, user)
    }

    pub(in crate::app) fn set_figures_of(&mut self, whose: FiguresOf) {
        if !self.is_setup_open() {
            self.setup.figures_of = whose;
        }
    }

    /// At the end of the setup the figures are those of the folder, whose settings name its account.
    pub(super) fn take_figures_of_folder(&mut self) {
        let account_id = &self.settings.account_id;
        let is_other = !account_id.is_empty() && account_id != self.account_id_in_use();
        self.setup.figures_of = if is_other {
            FiguresOf::Another(Owner {
                account_id: account_id.clone(),
                user_id: None,
            })
        } else {
            FiguresOf::User
        };
    }

    /// What the page says about the two fields.
    pub(crate) fn start_hint(&self) -> String {
        let is_unknown = matches!(self.setup.figures_of, FiguresOf::Unknown(_));
        if is_unknown && self.setup.start.known.is_some_and(is_something) {
            "These values are from the settings in this folder. If somebody else used them, enter your own.".to_owned()
        } else {
            self.setup.start.hint()
        }
    }

    /// What the app carries into `year` now, for the fields; `None` when it is known that these are
    /// the figures of another person.
    pub(super) fn known_into(&self, year: i32) -> Option<Carried> {
        let inputs = self.year_inputs(Person::Own, year);
        inputs
            .filter(|_| !matches!(self.setup.figures_of, FiguresOf::Another(_)))
            .map(|inputs| inputs.carried)
    }

    /// What is brought along when somebody without a start day types `first` in the settings: from
    /// a 1 January on what the app has carried into that year, as with the same answer to the
    /// bar.
    pub(in crate::app) fn carried_into_start(&self, first: Option<Date>) -> Option<BroughtAlong> {
        let first = first.filter(|_| self.settings.first_work_day.is_none())?;
        let year = first.year();
        let carried = self.known_into(year)?;
        let is_kept = Date::new(year, 1, 1) == Some(first) && is_something(carried);
        is_kept.then_some(BroughtAlong {
            year,
            vacation_days: carried.vacation_days,
            overtime_hours: carried.overtime_hours,
        })
    }

    /// The text beside "Counts from" in the settings. The figures of another person are not kept.
    pub(crate) fn start_day_text(&self) -> &'static str {
        let is_of_another = matches!(self.setup.figures_of, FiguresOf::Another(_));
        if self.settings.first_work_day.is_some() || is_of_another {
            "The day you started, or 1 January of the year from which the app shall count."
        } else {
            "The day you started, or 1 January of the year from which the app shall count. 1 January keeps what is carried into that year. You can change or delete it under Carryover below."
        }
    }

    /// Whether the card of the member says that they have no start day: not while a figure is
    /// carried into this year, which is right and which a start day would remove.
    pub(crate) fn misses_start(&self, id: i64) -> bool {
        let inputs = self.year_inputs(Person::Member(id), self.now.date().year());
        inputs
            .is_some_and(|inputs| inputs.first_work_day.is_none() && !is_something(inputs.carried))
    }

    /// The first year of this member that cannot be calculated without their start day.
    pub(crate) fn waits_for_start(&self, id: i64) -> Option<i32> {
        let inputs = self.carryover_inputs(Person::Member(id));
        inputs?.waiting_for_start(self.now.date().year())
    }

    /// The figures of the fields can change while the page is open: a job of the start ends, or
    /// another computer saves. A field that nobody has touched follows.
    pub(super) fn follow_known(&mut self) {
        let is_open = self.setup.step.is_some() && !self.is_setup_open();
        if let Some(now) = self.known_into(self.setup.start.year).filter(|_| is_open) {
            self.setup.start.follow(now);
        }
    }

    fn open_question(&mut self, form: StartForm) {
        self.fill_work();
        self.setup.start = form;
        self.setup.replaced_start = self.settings.first_work_day;
        self.setup.reason = SetupReason::StartDay;
        self.setup.step = Some(SetupStep::Start);
        self.setup.opened_on = Some(std::mem::replace(&mut self.page, Page::Settings));
    }

    /// Back to the page the question was opened on, without an answer. It is loaded as after a click
    /// on its tab: who the user is or a carryover may have come meanwhile.
    pub(super) fn leave_question(&mut self) -> Task<Message> {
        self.setup.step = None;
        let Some(page) = self.setup.opened_on.take() else {
            return Task::none();
        };
        self.page = page.clone();
        self.dispatch_page_load(&page)
    }

    /// Whether another computer has saved a start day since the pages were opened.
    pub(super) fn is_question_answered(&self) -> bool {
        self.is_start_question() && self.settings.first_work_day != self.setup.replaced_start
    }

    /// After each message: closes the pages when another computer has answered, and forgets the
    /// question once they are left, also for the token of somebody else.
    pub(super) fn follow_question(&mut self) -> Task<Message> {
        let mut load = Task::none();
        if !self.is_start_question() {
            return load;
        }
        if self.setup.step.is_some() && self.is_question_answered() {
            load = self.leave_question();
        }
        if !self.setup.step.is_some_and(SetupStep::is_after_connection) {
            self.setup.reason = SetupReason::Login;
            self.setup.opened_on = None;
        }
        load
    }
}

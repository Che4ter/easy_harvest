//! People who use the app already: a bar asks those without a start day for it, and a button
//! beside the text about years without bookings lets the others count from a later year. Both open
//! the last two pages of the setup, and nothing is saved before their last button.

use std::collections::BTreeMap;

use super::{SetupReason, SetupStep, Since, StartForm};
use crate::app::{EasyHarvest, Page, Person};
use easy_harvest_core::time::Date;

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

    /// The year the start day is asked for: this one when something is carried into it, otherwise
    /// the one in which this version ran for the first time, which was not carried on.
    pub(super) fn start_year_to_ask(&self) -> i32 {
        let this = self.now.date().year();
        let is_typed = |year| {
            let entry = self.settings.carryover.get(&year);
            entry.is_some_and(|entry| entry.is_user_defined)
        };
        let computed = self.person_pensum(Person::Own);
        let computed = computed.map(|own| &own.carryover);
        if is_typed(this)
            || computed.is_some_and(|years: &BTreeMap<_, _>| years.contains_key(&this))
        {
            return this;
        }
        let first = self.settings.midnight_split_since.map(Date::year);
        first.map_or(this, |first| first.min(this))
    }

    pub(super) fn answer_start(&mut self) {
        if self.asks_for_start() {
            let year = self.start_year_to_ask();
            self.open_question(StartForm::with_known(year, self.carried_now(year)));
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

    fn open_question(&mut self, form: StartForm) {
        self.fill_work();
        self.setup.start = form;
        self.setup.replaced_start = self.settings.first_work_day;
        self.setup.reason = SetupReason::StartDay;
        self.setup.step = Some(SetupStep::Start);
        self.setup.opened_on = Some(std::mem::replace(&mut self.page, Page::Settings));
    }

    /// Back to the page the question was opened on, without an answer.
    pub(super) fn leave_question(&mut self) {
        self.setup.step = None;
        if let Some(page) = self.setup.opened_on.take() {
            self.page = page;
        }
    }

    /// Whether another computer has saved a start day since the pages were opened.
    pub(super) fn is_question_answered(&self) -> bool {
        self.is_start_question() && self.settings.first_work_day != self.setup.replaced_start
    }

    /// After each message: closes the pages when another computer has answered, and forgets the
    /// question once they are left, also for the token of somebody else.
    pub(super) fn follow_question(&mut self) {
        if !self.is_start_question() {
            return;
        }
        if self.setup.step.is_some() && self.is_question_answered() {
            self.leave_question();
        }
        if !self.setup.step.is_some_and(SetupStep::is_after_connection) {
            self.setup.reason = SetupReason::Login;
            self.setup.opened_on = None;
        }
    }
}

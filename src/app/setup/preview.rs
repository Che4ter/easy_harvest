//! The balance on the last page of the setup, calculated before anything is saved.

use std::pin::pin;
use std::time::Duration;

use iced::futures::SinkExt as _;

use super::start::{short, vacation_days_text};
use super::{FiguresOf, SetupReason, SetupStep};
use crate::app::carryover::{YearNotLoaded, compute_years, mark_before_job, remove_adopted_zeros};
use crate::app::pensum::{JustRead, entry_mut};
use crate::app::person::YearInputs;
use crate::app::tasks::{calculate_year, load_bookings};
use crate::app::{EasyHarvest, Message, Person, SetupMsg, Task, without_full_stop};
use crate::ui::{Decimals, is_negative, signed};
use easy_harvest_core::state::pensum_history::CalculatedWith;
use easy_harvest_core::time::Date;
use easy_harvest_harvest::client::{HarvestClient, HarvestError};

/// So many hours more or less than what was brought along are hardly earned within a year. A start
/// day that is wrong by a month is 170 h at 100 %.
const UNUSUAL_HOURS: f64 = 100.0;

/// So long the last button waits for the balance. Harvest mostly answers within a second or two;
/// after "too many requests" it can take minutes.
const PATIENCE: Duration = Duration::from_secs(10);

/// What the last page knows of the balance.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) enum Preview {
    /// The bookings are on their way.
    #[default]
    Loading,
    /// They are still on their way after [`PATIENCE`].
    Slow,
    /// It cannot be calculated now; the text says why.
    Failed(String),
    Known(Balance),
}

/// What the overtime and the vacation page will show, up to yesterday.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Balance {
    pub overtime: f64,
    /// What the pages show without the change, for somebody who uses the app already.
    pub until_now: Option<UntilNow>,
    /// The vacation days booked in the whole year.
    pub booked_days: f64,
    pub days_left: f64,
}

/// Hours with their sign and one decimal, or two when they need them.
fn hours_text(hours: f64) -> String {
    let hundredths = (hours * 100.0).round();
    let decimals = if hundredths % 10.0 == 0.0 {
        Decimals::One
    } else {
        Decimals::Two
    };
    signed(hundredths / 100.0, decimals)
}

/// The figures a new start day replaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct UntilNow {
    pub overtime: f64,
    pub days_left: f64,
}

impl Balance {
    /// Whether it does not go with the `brought_overtime`: then something typed is likely wrong.
    pub(crate) fn is_unusual(&self, brought_overtime: f64) -> bool {
        (self.overtime - brought_overtime).abs() > UNUSUAL_HOURS
            || is_negative(self.days_left, Decimals::Two)
    }

    pub(crate) fn sentence(&self) -> String {
        let (booked, left) = (vacation_days_text(self.booked_days), short(self.days_left));
        let are = |days: &str| if days == "1" { "is" } else { "are" };
        let now = hours_text(self.overtime);
        let compared = match self.until_now.map(|before| hours_text(before.overtime)) {
            None => ".".to_owned(),
            Some(before) if before == now => ", as until now.".to_owned(),
            Some(before) => format!(". Until now it was {before} h."),
        };
        let days = self.until_now.map(|before| short(before.days_left));
        let days = days.filter(|before| *before != left);
        let days = days.map_or_default(|before| format!(" Until now it was {before}."));
        format!(
            "By yesterday that gives {now} h overtime{compared} {booked} {} booked this year, {left} {} left.{days}",
            are(&short(self.booked_days)),
            are(&left)
        )
    }
}

/// Why there is no balance. `Display` is the reason in the text of the page.
#[derive(Debug, thiserror::Error)]
enum PreviewError {
    #[error(transparent)]
    PastYear(#[from] YearNotLoaded),
    #[error(transparent)]
    Harvest(#[from] HarvestError),
}

impl PreviewError {
    /// Logs the request that failed, and returns the text.
    fn report(&self) -> String {
        let (Self::PastYear(YearNotLoaded { source, .. }) | Self::Harvest(source)) = self;
        crate::app::report(source);
        self.to_string()
    }
}

/// What a balance is calculated from.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PreviewInputs {
    /// The past years whose result is not known, in order.
    past: Vec<(YearInputs, CalculatedWith)>,
    this_year: YearInputs,
    /// This year as the pages calculate it before anything is saved.
    until_now: Option<YearInputs>,
    /// Yesterday: today is hardly ever booked yet.
    until: Date,
}

impl PreviewInputs {
    /// Without the user: that they are known a moment later changes no balance.
    fn new(
        past: Vec<(YearInputs, CalculatedWith)>,
        this_year: YearInputs,
        until_now: Option<YearInputs>,
        until: Date,
    ) -> Self {
        let anybody = |inputs| YearInputs {
            user_id: None,
            ..inputs
        };
        Self {
            past: past
                .into_iter()
                .map(|(inputs, with)| (anybody(inputs), with))
                .collect(),
            this_year: anybody(this_year),
            until_now: until_now.map(anybody),
            until,
        }
    }

    /// Loads the bookings, with the functions behind the pages and the carryover jobs.
    ///
    /// # Errors
    ///
    /// - [`PreviewError::PastYear`] when the bookings of a year before this one do not come.
    /// - [`PreviewError::Harvest`] when those of this year or the user do not.
    async fn balance(
        self,
        client: HarvestClient,
        user_id: Option<i64>,
    ) -> Result<Balance, PreviewError> {
        let user_id = match user_id {
            Some(id) => id,
            None => client.get_current_user().await?.id,
        };
        let mut this_year = self.this_year;
        let results = compute_years(&client, user_id, self.past, self.until).await?;
        if let Some(last) = results.get(&this_year.year) {
            this_year.carried = last.into();
        }
        let year = load_bookings(&client, user_id, this_year.year).await?;
        let (balance, vacation) = calculate_year(&year, &this_year, self.until);
        let until_now = self.until_now;
        let until_now = until_now.map(|inputs| calculate_year(&year, &inputs, self.until));
        Ok(Balance {
            overtime: balance.total_balance,
            until_now: until_now.map(|(balance, vacation)| UntilNow {
                overtime: balance.total_balance,
                days_left: vacation.days_remaining,
            }),
            booked_days: vacation.days_taken,
            days_left: vacation.days_remaining,
        })
    }
}

/// Waits for the balance `number`. After `patience` it says once that this takes long.
fn wait_for(
    number: u64,
    balance: impl Future<Output = Result<Balance, PreviewError>> + Send + 'static,
    patience: Duration,
) -> Task<Message> {
    let messages = iced::stream::channel(1, async move |mut messages| {
        let mut balance = pin!(balance);
        let in_time = tokio::time::timeout(patience, &mut balance).await;
        let result = if let Ok(result) = in_time {
            result
        } else {
            let slow = messages.send(SetupMsg::PreviewIsSlow(number)).await;
            if slow.is_err() {
                // Nobody listens any more: the page was left.
                return;
            }
            balance.await
        };
        let result = result.map_err(|e| e.report());
        let told = messages.send(SetupMsg::Previewed(number, result)).await;
        if told.is_err() {
            tracing::debug!("the balance came after its page was left");
        }
    });
    Task::run(messages, Message::Setup)
}

impl EasyHarvest {
    /// What the pages would be calculated from after the last button. Everything is put back.
    fn preview_inputs(&mut self) -> Option<PreviewInputs> {
        let profile = if self.is_second_computer() {
            None
        } else {
            Some(self.confirmed_profile().ok()?)
        };
        let adjustments = self.setup.adjustments;
        let today = self.now.date();
        let until_now = (!self.is_setup_open()
            && !matches!(self.setup.figures_of, FiguresOf::Another(_)))
        .then(|| self.year_inputs(Person::Own, today.year()))
        .flatten();
        let tried = self.try_out(|app| {
            let mut brought_along = None;
            if let Some(profile) = &profile {
                let change = app.enter_profile(profile);
                app.change_history_in_memory(|history| change.apply(history));
                let first = profile.first_work_day.map(Date::year);
                brought_along = first.and_then(|year| app.typed_before(year));
            }
            let files = app.other_files();
            app.change_history_in_memory(|history| {
                if files.settings.zero_carryovers_checked.is_none()
                    && let Some(own) = entry_mut(history, Person::Own)
                {
                    remove_adopted_zeros(own, files.settings.first_work_day);
                }
                let just_read = JustRead {
                    settings: true,
                    team: false,
                    adjustments,
                };
                mark_before_job(history, Person::Own, &files, just_read, today.year());
            });
            Some((brought_along, app.current_inputs(today, until_now)))
        });
        let (brought_along, inputs) = tried?;
        self.setup.brought_along = brought_along;
        inputs
    }

    /// What the pages are calculated from now, to compare with `until_now`.
    fn current_inputs(&self, today: Date, until_now: Option<YearInputs>) -> Option<PreviewInputs> {
        let (past, _) = self.years_to_calculate(Person::Own)?;
        let this_year = self.year_inputs(Person::Own, today.year())?;
        let until = today.add_days(-1)?;
        Some(PreviewInputs::new(past, this_year, until_now, until))
    }

    /// After each message: asks for the balance while the last page is open, and again when it is
    /// calculated from something else than before. `None` when nothing is to be asked for.
    pub(super) fn follow_preview(&mut self) -> Option<Task<Message>> {
        let client = self.client.clone();
        let is_open = self.setup.step == Some(SetupStep::Check);
        let wanted = client.filter(|_| is_open);
        let Some((client, inputs)) =
            wanted.and_then(|client| Some((client, self.preview_inputs()?)))
        else {
            self.forget_preview();
            return None;
        };
        if self.setup.previewed.as_ref() == Some(&inputs) {
            return None;
        }
        self.forget_preview();
        self.setup.preview_gen += 1;
        let number = self.setup.preview_gen;
        self.setup.previewed = Some(inputs.clone());
        let balance = inputs.balance(client, self.harvest_user_id);
        let (task, requests) = wait_for(number, balance, PATIENCE).abortable();
        self.setup.preview_requests = Some(requests.abort_on_drop());
        Some(task)
    }

    /// Whether something typed is likely wrong. What another computer has saved is not asked about.
    pub(crate) fn is_unusual(&self, balance: &Balance) -> bool {
        if self.setup.reason == SetupReason::SecondComputer {
            return false;
        }
        let brought = self.setup.brought_along;
        balance.is_unusual(brought.map_or(0.0, |brought| brought.overtime_hours))
    }

    /// Forgets the balance and does not wait for one that is on its way.
    pub(super) fn forget_preview(&mut self) {
        self.setup.preview = Preview::Loading;
        self.setup.previewed = None;
        self.setup.preview_requests = None;
    }

    /// From now on the last button does not wait for the balance `number`.
    pub(super) fn on_preview_is_slow(&mut self, number: u64) {
        if number == self.setup.preview_gen && self.setup.preview == Preview::Loading {
            self.setup.preview = Preview::Slow;
        }
    }

    pub(super) fn on_previewed(&mut self, number: u64, result: Result<Balance, String>) {
        if number != self.setup.preview_gen || self.setup.previewed.is_none() {
            return;
        }
        self.setup.preview = match result {
            Ok(balance) => Preview::Known(balance),
            Err(e) => Preview::Failed(format!(
                "The balance cannot be calculated now: {}. You can start anyway.",
                without_full_stop(&e)
            )),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::harvest_stub::messages;

    /// The messages when the balance comes after `needs` and the button waits for `patience`.
    async fn told(needs: u64, patience: u64) -> Vec<Message> {
        let balance = Balance {
            overtime: 1.0,
            until_now: None,
            booked_days: 0.0,
            days_left: 5.0,
        };
        let answer = async move {
            tokio::time::sleep(Duration::from_millis(needs)).await;
            Ok(balance)
        };
        messages(wait_for(7, answer, Duration::from_millis(patience))).await
    }

    #[tokio::test]
    async fn only_a_balance_that_takes_long_is_told_before_it_comes() {
        let slow = told(50, 1).await;
        let [
            Message::Setup(SetupMsg::PreviewIsSlow(7)),
            Message::Setup(SetupMsg::Previewed(7, Ok(_))),
        ] = slow[..]
        else {
            panic!("{slow:?}");
        };
        let fast = told(0, 60_000).await;
        let [Message::Setup(SetupMsg::Previewed(7, Ok(_)))] = fast[..] else {
            panic!("{fast:?}");
        };
    }
}

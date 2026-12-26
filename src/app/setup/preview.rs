//! The balance on the last page of the setup, calculated before anything is saved.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::pin::pin;
use std::time::Duration;

use iced::futures::SinkExt as _;

use super::start::{short, vacation_days_text};
use super::{SetupReason, SetupStep};
use crate::app::person::Entered;
use crate::app::tasks::{calculate_year, load_bookings};
use crate::app::{EasyHarvest, Message, Person, SetupMsg, Task, report, without_full_stop};
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::carryover::{Facts, year_starts};
use easy_harvest_core::show::{Decimals, is_negative, signed};
use easy_harvest_core::state::pensum_history::Carried;
use easy_harvest_core::stats::{HolidayStats, YearBalance};
use easy_harvest_core::time::Date;
use easy_harvest_harvest::client::{HarvestClient, HarvestError};

/// So many hours more or less than what was brought along are hardly earned within a year. A start
/// day that is wrong by a month is 170 h at 100 %.
const UNUSUAL_HOURS: f64 = 100.0;

/// So long the last button waits for the balance. Harvest mostly answers within a second or two;
/// after "too many requests" it can take minutes.
const PATIENCE: Duration = Duration::from_secs(10);

/// What the last page knows of the balance. Made for each drawing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Preview {
    /// The bookings are on their way.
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

/// The bookings that the balance is calculated from, and the request for them.
#[derive(Debug, Default)]
pub(super) struct BalanceLoad {
    /// The number of the last request; the answer of an earlier one is not used.
    pub number: u64,
    /// What that request was for; `None` when there is none.
    asked: Option<Wanted>,
    requests: Option<iced::task::Handle>,
    phase: Phase,
    /// By year, everything that `asked` names.
    booked: Option<Booked>,
}

type Booked = BTreeMap<i32, BookedHours>;

/// The years of the bookings, and the day they are asked for on: the next one has more.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    years: RangeInclusive<i32>,
    on: Date,
}

/// How far a request is that has not brought the bookings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Running,
    Slow,
    Failed(String),
}

impl BalanceLoad {
    /// Whether nothing more has to be asked for.
    fn covers(&self, wanted: &Wanted) -> bool {
        self.asked.as_ref().is_some_and(|asked| {
            let (asked_for, years) = (&asked.years, &wanted.years);
            let has_years = asked_for.contains(years.start()) && asked_for.contains(years.end());
            has_years && asked.on == wanted.on
        })
    }
}

/// Everything booked in `years`.
async fn load(
    client: HarvestClient,
    user_id: Option<i64>,
    years: RangeInclusive<i32>,
) -> Result<Booked, HarvestError> {
    let user_id = match user_id {
        Some(id) => id,
        None => client.get_current_user().await?.id,
    };
    let entries = load_bookings(&client, user_id, years.clone()).await?;
    Ok(BookedHours::by_year(&entries, years))
}

/// Waits for the answer `number`. After `patience` it says once that this takes long.
fn wait_for(
    number: u64,
    answer: impl Future<Output = Result<Booked, String>> + Send + 'static,
    patience: Duration,
) -> Task<Message> {
    let messages = iced::stream::channel(1, async move |mut messages| {
        let mut answer = pin!(answer);
        let in_time = tokio::time::timeout(patience, &mut answer).await;
        let result = if let Ok(result) = in_time {
            result
        } else {
            let slow = messages.send(SetupMsg::PreviewIsSlow(number)).await;
            if slow.is_err() {
                // Nobody listens any more: the setup was left.
                return;
            }
            answer.await
        };
        let told = messages.send(SetupMsg::Previewed(number, result)).await;
        if told.is_err() {
            tracing::debug!("the bookings came after the setup was left");
        }
    });
    Task::run(messages, Message::Setup)
}

type Figures = (YearBalance, HolidayStats);

/// This year of `facts` up to `until`; `None` while a year is not there.
fn figures(facts: &Facts<'_>, booked: &Booked, until: Date, this_year: i32) -> Option<Figures> {
    let start = year_starts(facts, booked, this_year).start_of(this_year)?;
    let inputs = facts.year(this_year, start);
    Some(calculate_year(booked.get(&this_year)?, &inputs, until))
}

impl EasyHarvest {
    /// What the pages are calculated from after the last button: what is saved, with what was typed.
    /// `None` while an answer is missing, and while the history cannot be used.
    fn draft_facts(&self) -> Option<Entered> {
        let saved_tasks = &self.settings.holiday_task_ids;
        if self.is_second_computer() {
            return Some(Entered {
                employment: self.employment_of(Person::Own)?,
                weekly_hours: self.settings.total_weekly_hours,
                vacation_tasks: saved_tasks.clone(),
            });
        }
        let profile = self.confirmed_profile().ok()?;
        Some(Entered {
            employment: self.facts_with(&profile)?,
            weekly_hours: profile.weekly_hours,
            vacation_tasks: profile
                .vacation_task_ids
                .unwrap_or_else(|| saved_tasks.clone()),
        })
    }

    /// What will count as left from before the start day: typed on the page before, or earlier in
    /// the settings.
    pub(super) fn brought_along(&self) -> Option<Carried> {
        let draft = self.draft_facts()?;
        let year = draft.employment.first_work_day?.year();
        let start = self.with_entered(Person::Own, &draft, |facts| {
            year_starts(facts, &Booked::new(), year).start_of(year)
        });
        start??.typed()
    }

    /// Whether the last page compares with what the pages show without the change.
    fn compares_with_saved(&self) -> bool {
        !self.is_setup_open() && !self.has_figures_of_another()
    }

    /// The bookings for the balance of `draft`, and of what is saved when it is compared.
    fn wanted_bookings(&self, draft: &Entered) -> Wanted {
        let on = self.now.date();
        let saved = self.first_work_day(Person::Own);
        let saved = saved.filter(|_| self.compares_with_saved());
        let days = [draft.employment.first_work_day, saved];
        let first = days.into_iter().flatten().map(Date::year).min();
        Wanted {
            years: first.map_or(on.year(), |first| first.min(on.year()))..=on.year(),
            on,
        }
    }

    /// The balance, or what the last page says in its place.
    pub(crate) fn preview(&self) -> Preview {
        if let Some(balance) = self.draft_balance() {
            return Preview::Known(balance);
        }
        match &self.setup.balance.phase {
            Phase::Running => Preview::Loading,
            Phase::Slow => Preview::Slow,
            Phase::Failed(why) => Preview::Failed(why.clone()),
        }
    }

    /// Up to yesterday: today is hardly ever booked yet.
    fn draft_balance(&self) -> Option<Balance> {
        let draft = self.draft_facts()?;
        let wanted = self.wanted_bookings(&draft);
        let load = &self.setup.balance;
        let booked = load.booked.as_ref().filter(|_| load.covers(&wanted))?;
        let (until, this_year) = (wanted.on.add_days(-1)?, wanted.on.year());
        let read = |facts: &Facts<'_>| figures(facts, booked, until, this_year);
        let (balance, vacation) = self.with_entered(Person::Own, &draft, read)??;
        let until_now = self.compares_with_saved();
        let until_now = until_now.then(|| self.with_facts(Person::Own, read)?);
        Some(Balance {
            overtime: balance.total_balance,
            until_now: until_now.flatten().map(|(balance, vacation)| UntilNow {
                overtime: balance.total_balance,
                days_left: vacation.days_remaining,
            }),
            booked_days: vacation.days_taken,
            days_left: vacation.days_remaining,
        })
    }

    /// After each message: asks for the bookings when the last page is open and needs some that are
    /// neither there nor on their way. They stay while another page of the setup is open, so other
    /// figures ask for nothing. `None` when nothing is to be asked for.
    pub(super) fn follow_preview(&mut self) -> Option<Task<Message>> {
        let Some(client) = self.client.clone().filter(|_| self.setup.step.is_some()) else {
            self.forget_preview();
            return None;
        };
        if self.setup.step != Some(SetupStep::Check) {
            // The next time the page is opened they are asked for again.
            if matches!(self.setup.balance.phase, Phase::Failed(_)) {
                self.forget_preview();
            }
            return None;
        }
        let wanted = self.wanted_bookings(&self.draft_facts()?);
        if self.setup.balance.covers(&wanted) {
            return None;
        }
        let years = wanted.years.clone();
        self.forget_preview();
        let number = self.setup.balance.number;
        let user_id = self.harvest_user_id;
        let answer = async move {
            let booked = load(client, user_id, years).await;
            booked.map_err(|e| report(&e))
        };
        let (task, requests) = wait_for(number, answer, PATIENCE).abortable();
        self.setup.balance.asked = Some(wanted);
        self.setup.balance.requests = Some(requests.abort_on_drop());
        Some(task)
    }

    /// Whether something typed is likely wrong. What another computer has saved is not asked about.
    pub(crate) fn is_unusual(&self, balance: &Balance) -> bool {
        if self.setup.reason == SetupReason::SecondComputer {
            return false;
        }
        let brought = self.brought_along();
        balance.is_unusual(brought.map_or(0.0, |brought| brought.overtime_hours))
    }

    /// Forgets the bookings and does not wait for those that are on their way.
    pub(in crate::app) fn forget_preview(&mut self) {
        self.setup.balance = BalanceLoad {
            number: self.setup.balance.number + 1,
            ..BalanceLoad::default()
        };
    }

    /// From now on the last button does not wait for the answer `number`.
    pub(super) fn on_preview_is_slow(&mut self, number: u64) {
        let load = &mut self.setup.balance;
        if number == load.number && load.booked.is_none() {
            load.phase = Phase::Slow;
        }
    }

    pub(super) fn on_previewed(&mut self, number: u64, result: Result<Booked, String>) {
        let load = &mut self.setup.balance;
        if number != load.number || load.asked.is_none() {
            return;
        }
        match result {
            Ok(booked) => load.booked = Some(booked),
            Err(e) => {
                load.phase = Phase::Failed(format!(
                    "The balance cannot be calculated now: {}. You can start anyway.",
                    without_full_stop(&e)
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::harvest_stub::messages;

    /// The messages when the answer comes after `needs` and the button waits for `patience`.
    async fn told(needs: u64, patience: u64) -> Vec<Message> {
        let answer = async move {
            tokio::time::sleep(Duration::from_millis(needs)).await;
            Ok(Booked::new())
        };
        messages(wait_for(7, answer, Duration::from_millis(patience))).await
    }

    #[tokio::test]
    async fn only_an_answer_that_takes_long_is_told_before_it_comes() {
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

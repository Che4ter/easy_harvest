//! The lines of the red banner, each with what it is about.

use std::fmt::Display;

use easy_harvest_core::time::Date;
use easy_harvest_store::StoreError;
use easy_harvest_store::io::{LoadProblem, problem_banner};

use crate::app::conflict_copies::KnownCopies;
use crate::app::late_booking::SharedSetting;
use crate::app::pensum::Changer;
use crate::app::person::Person;
use crate::app::schema::FolderProblem;
use crate::app::work_day_save::DayChange;

/// What a line is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Topic {
    /// Saved files that could not be read, or were reset.
    Files,
    Logging,
    /// `settings.json` could not be read at startup.
    SettingsRead,
    /// Nothing is written into the unread `settings.json`.
    SettingsUnreadable,
    SettingsSave,
    DataFolder,
    /// The number of the data folder could not be written.
    FolderNumber,
    /// Work off the thread of the window that has crashed.
    Work,
    Autostart,
    /// The saved project list of the account before.
    ProjectCache,
    /// What the split at midnight did, or could not do.
    Midnight,
    /// The file for which that split waits.
    MidnightWait,
    /// This change of this day, which could not be saved.
    WorkDaySave(Date, DayChange),
    /// The file of this year and month, which the user opened, is missing.
    MonthMissing(i32, u32),
    /// The times typed for a work day.
    WorkDayInput,
    /// Nothing was saved over what another computer saved for this work day.
    WorkDayChanged(Date),
    Templates,
    Favorites,
    Budgets,
    ProjectLayout,
    TeamSettings,
    TeamRoster,
    /// This member, who could not be removed.
    MemberRemoval(i64),
    Adjustments,
    /// The first work day typed for this member.
    MemberStartDay(i64),
    /// The search for this member's first work day.
    FirstWorkDayDetection(i64),
    MemberRemoved,
    Profile,
    Day,
    Assignments,
    Vacation,
    Billable,
    Overtime,
    BudgetHours,
    ManagedBudgets,
    /// A change in Harvest of the booking with this id that failed.
    BookingDeletion(i64),
    TimerStart(i64),
    TimerStop(i64),
    /// What one sent entry, booking or change did not do, by its number: the same words about
    /// another one are another line.
    EntrySave(u64),
    EntryTimer(u64),
    VacationBooking(u64),
    Correction,
    /// A change in Harvest for an account that is no longer in use.
    LeftAccount(u64),
    UpdateRuns,
    /// The bookings of the user in earlier years.
    OwnPastYears,
    /// Those of the members.
    TeamPastYears,
    /// A change that the carryover of `who` into `into`, taken over from an older version, does not
    /// count.
    NotCounted {
        who: Person,
        into: i32,
    },
    /// A change of this setting that such a carryover of somebody does not count.
    SharedNotCounted(SharedSetting),
    /// The facts cannot be used.
    Facts,
    /// A change of the facts that could not be written: one the user made, or the app's own.
    FactsSave {
        by_user: bool,
    },
    FactsNotStarted,
    /// What other computers write into the file with this name does not arrive.
    NotRead(&'static str),
    /// The earlier entries of this member count again.
    EarlierEntries(i64),
    /// An older version has saved in the data folder.
    OlderVersion,
    /// Copies that a sync program has put into the data folder.
    ConflictCopies,
    /// A change that the data folder did not take, because a newer version has changed its files.
    Refused,
    /// Somebody wanted to quit without having seen the other lines.
    QuitHeld,
}

impl Topic {
    /// Whether it is a change in Harvest that has failed. Nobody else tells about it.
    pub(crate) const fn is_change_in_harvest(self) -> bool {
        matches!(
            self,
            Self::BookingDeletion(_)
                | Self::TimerStart(_)
                | Self::TimerStop(_)
                | Self::EntrySave(_)
                | Self::EntryTimer(_)
                | Self::VacationBooking(_)
                | Self::Correction
                | Self::LeftAccount(_)
                | Self::UpdateRuns
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    topic: Topic,
    text: String,
}

/// The lines of the red banner and those of them the user has closed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Notices {
    lines: Vec<Line>,
    /// Closed since the last thing the user did. Only what the clock tries again asks for them.
    closed: Vec<Line>,
    /// The last number given to a failed change that has none of its own.
    last_number: u64,
    times_told: u64,
    /// A save that a page of its own tells about.
    refusal: Option<Refusal>,
    /// The conflict copies in the data folder that the user knows of.
    pub(in crate::app) copies: KnownCopies,
}

/// A save that the data folder has refused.
#[derive(Debug, Clone)]
struct Refusal {
    problem: FolderProblem,
    /// The text of its error.
    text: String,
    /// The user, when one of several was theirs.
    whose: Changer,
    /// The lines that were there before.
    before: Vec<Line>,
}

impl Refusal {
    /// Whether `line` tells about the refused save. Another file can be too new in the same words:
    /// when it was loaded, or in an earlier line.
    fn is_told_by(&self, line: &Line) -> bool {
        let is_about_save = line.topic != Topic::Files && line.text.contains(&self.text);
        is_about_save && !self.before.contains(line)
    }

    /// `self` and the `later` one, as one.
    fn and(self, later: Self) -> Self {
        let whose = if self.whose == Changer::User {
            self.whose
        } else {
            later.whose
        };
        Self {
            whose,
            before: self.before,
            ..later
        }
    }
}

fn failure_text(what: &str, cause: &str) -> String {
    let cause = cause.lines().collect::<Vec<_>>().join(" ");
    format!("{what}: {cause}")
}

/// The closed lines at some moment.
pub(crate) struct Closed(Vec<Line>);

impl Notices {
    /// A number for the topic of a failed change.
    pub(crate) fn next_number(&mut self) -> u64 {
        self.last_number += 1;
        self.last_number
    }

    /// Every save that has failed with `error` says so here, and `whose` change it held, before it
    /// tells anything: a data folder that this version must not write to has a page of its own.
    pub(crate) fn note_refusal(&mut self, error: &StoreError, whose: Changer) {
        if let Some(problem) = FolderProblem::of(error).filter(FolderProblem::needs_page) {
            self.note_problem(problem, error.to_string(), whose);
        }
    }

    /// [`Self::note_refusal`] for a save that did not come about because of the `problem` of the
    /// folder. The lines with `text` tell it.
    pub(crate) fn note_problem(&mut self, problem: FolderProblem, text: String, whose: Changer) {
        self.add_refusal(Refusal {
            problem,
            text,
            whose,
            before: self.lines.clone(),
        });
    }

    /// Whether the page about the folder comes after this message.
    pub(crate) const fn has_refusal(&self) -> bool {
        self.refusal.is_some()
    }

    /// What the data folder has refused during this message belongs to a change of the user.
    pub(crate) fn blame_user(&mut self) {
        if let Some(refusal) = &mut self.refusal {
            refusal.whose = Changer::User;
        }
    }

    fn add_refusal(&mut self, later: Refusal) {
        self.refusal = Some(match self.refusal.take() {
            Some(earlier) => earlier.and(later),
            None => later,
        });
    }

    /// Why the data folder has refused a save since the last call, and whose change it held. The
    /// lines about that go: the page says it.
    pub(crate) fn take_refusal(&mut self) -> Option<(FolderProblem, Changer)> {
        let refusal = self.refusal.take()?;
        self.lines.retain(|line| !refusal.is_told_by(line));
        Some((refusal.problem, refusal.whose))
    }

    /// How often something was told, also the same line again.
    pub(crate) const fn times_told(&self) -> u64 {
        self.times_told
    }

    /// `text` at the end, beside what is there about `topic`; a line that is there stays one.
    pub(crate) fn add(&mut self, topic: Topic, text: impl Into<String>) {
        self.times_told += 1;
        let text = text.into();
        if !self.is_told(topic, &text) {
            self.lines.push(Line { topic, text });
        }
    }

    /// `text` in the place of the line about `topic`, or at the end without one.
    pub(crate) fn tell(&mut self, topic: Topic, text: impl Into<String>) {
        self.times_told += 1;
        let line = Line {
            topic,
            text: text.into(),
        };
        let place = self.lines.iter().position(|old| old.topic == topic);
        self.remove(topic);
        let place = place.unwrap_or(self.lines.len());
        self.lines.insert(place, line);
    }

    /// The line about `topic` is "`what`: cause" from now on, a closed one too. Without one nothing
    /// happens.
    pub(crate) fn retell(&mut self, topic: Topic, what: &str, cause: &str) {
        self.reword(topic, &failure_text(what, cause));
    }

    /// The line about `topic` is `text` from now on, a closed one too. Without one nothing happens.
    pub(crate) fn reword(&mut self, topic: Topic, text: &str) {
        let lines = self.lines.iter_mut().chain(&mut self.closed);
        for line in lines.filter(|line| line.topic == topic) {
            text.clone_into(&mut line.text);
        }
    }

    /// How something about `topic` ended: a failure is the line "`what`: cause" in the place of an
    /// earlier one, and a success removes that line. The other lines stay.
    pub(crate) fn outcome<T, E: Display>(
        &mut self,
        topic: Topic,
        what: &str,
        result: &Result<T, E>,
    ) {
        match result {
            Ok(_) => self.remove(topic),
            Err(e) => {
                self.tell(topic, failure_text(what, &e.to_string()));
            }
        }
    }

    /// What is said about the `problems` of loads.
    pub(crate) fn add_problems(&mut self, problems: impl IntoIterator<Item = LoadProblem>) {
        let problems: Vec<_> = problems.into_iter().collect();
        for line in problem_banner(&problems)
            .iter()
            .flat_map(|text| text.lines())
        {
            self.add(Topic::Files, line);
        }
    }

    /// [`Self::add`] for each line of `other`.
    pub(crate) fn append(&mut self, other: Self) {
        if let Some(mut refusal) = other.refusal {
            refusal.before.extend_from_slice(&self.lines);
            self.add_refusal(refusal);
        }
        for line in other.lines {
            self.add(line.topic, line.text);
        }
    }

    pub(crate) fn remove(&mut self, topic: Topic) {
        self.remove_where(|old| old == topic);
    }

    /// What the lines are about.
    pub(crate) fn topics(&self) -> Vec<Topic> {
        self.lines.iter().map(|line| line.topic).collect()
    }

    pub(crate) fn remove_where(&mut self, is_over: impl Fn(Topic) -> bool) {
        self.lines.retain(|line| !is_over(line.topic));
    }

    pub(crate) fn is_told(&self, topic: Topic, text: &str) -> bool {
        let mut lines = self.lines.iter();
        lines.any(|line| line.topic == topic && line.text == text)
    }

    /// Removes all lines but the one about conflict copies: it tells of no failure, which would be
    /// said again, but of files that are still there. What was closed stays closed.
    pub(crate) fn clear(&mut self) {
        self.remove_where(|topic| topic != Topic::ConflictCopies);
    }

    /// All lines, one below the other.
    #[cfg(test)]
    pub(crate) fn text(&self) -> Option<String> {
        self.text_where(|_| true)
    }

    /// [`Self::text`] of the lines that `is_shown` names. What was not saved twice for the same
    /// reason, once for the user and once for the app, is one line: the facts, and a work day for
    /// which the split at midnight waits too.
    pub(crate) fn text_where(&self, is_shown: impl Fn(Topic) -> bool) -> Option<String> {
        let is_facts_save = |line: &Line| matches!(line.topic, Topic::FactsSave { .. });
        let is_told_by_user = |line: &Line| {
            let mut same = self.lines.iter().filter(|other| other.text == line.text);
            line.topic == Topic::MidnightWait
                && same.any(|other| matches!(other.topic, Topic::WorkDaySave(..)))
        };
        let mut shown = Vec::new();
        for line in self.lines.iter().filter(|line| is_shown(line.topic)) {
            if is_told_by_user(line) {
                continue;
            }
            if !is_facts_save(line) || !shown.contains(&line.text.as_str()) {
                shown.push(&line.text);
            }
        }
        (!shown.is_empty()).then(|| shown.join("\n"))
    }

    /// The user closes the lines that `is_shown` names.
    pub(crate) fn close(&mut self, is_shown: impl Fn(Topic) -> bool) {
        let lines = std::mem::take(&mut self.lines).into_iter();
        let (shown, left): (Vec<_>, _) = lines.partition(|line| is_shown(line.topic));
        self.lines = left;
        self.closed.extend(shown);
    }

    /// Takes away again what was added although the user closed it.
    pub(crate) fn hide_closed(&mut self) {
        self.lines.retain(|line| !self.closed.contains(line));
    }

    pub(crate) fn forget_closed(&mut self, topic: Topic) {
        self.closed.retain(|line| line.topic != topic);
    }

    pub(crate) fn forget_all_closed(&mut self) {
        self.closed.clear();
    }

    pub(crate) fn closed(&self) -> Closed {
        Closed(self.closed.clone())
    }

    pub(crate) fn set_closed(&mut self, closed: Closed) {
        self.closed = closed.0;
    }
}

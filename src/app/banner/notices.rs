//! The lines of the red banner, each with what it is about.

use std::fmt::Display;

use easy_harvest_core::time::Date;
use easy_harvest_store::io::{LoadProblem, problem_banner};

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
    Autostart,
    /// The saved project list of the account before.
    ProjectCache,
    /// What the split at midnight did, or could not do.
    Midnight,
    /// The month file for this day.
    WorkDaySave(Date),
    /// The times typed for a work day.
    WorkDayInput,
    /// Nothing was saved over what another computer saved for a work day.
    WorkDayChanged,
    Templates,
    Favorites,
    Budgets,
    ProjectLayout,
    TeamSettings,
    TeamRoster,
    Adjustments,
    MemberStartDay,
    FirstWorkDayDetection,
    MemberRemoved,
    Profile,
    Day,
    Assignments,
    Vacation,
    Billable,
    Overtime,
    BudgetHours,
    ManagedBudgets,
    BookingDeletion,
    TimerStart,
    TimerStop,
    EntrySave,
    EntryTimer,
    VacationBooking,
    Correction,
    /// A change in Harvest for an account that is no longer in use.
    LeftAccount,
    UpdateRuns,
    OwnCarryover,
    TeamCarryover,
    /// A change that the carryover into `into`, taken over from an older version, does not count.
    NotCounted {
        into: i32,
        /// Whether "Recalculate All" counts it.
        is_calculated: bool,
    },
    /// The pensum history cannot be used.
    History,
    HistorySave,
    HistoryNotStarted,
    /// What other computers write into the pensum history does not arrive.
    HistoryNotRead,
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
}

/// The closed lines at some moment.
pub(crate) struct Closed(Vec<Line>);

impl Notices {
    /// `text` at the end.
    pub(crate) fn add(&mut self, topic: Topic, text: impl Into<String>) {
        let text = text.into();
        self.lines.push(Line { topic, text });
    }

    /// [`Self::add`], unless this line is there already.
    pub(crate) fn add_once(&mut self, topic: Topic, text: impl Into<String>) {
        let text = text.into();
        if !self.is_told(topic, &text) {
            self.add(topic, text);
        }
    }

    /// `text` in the place of the line about `topic`, or at the end without one.
    pub(crate) fn tell(&mut self, topic: Topic, text: impl Into<String>) {
        let line = Line {
            topic,
            text: text.into(),
        };
        let place = self.lines.iter().position(|old| old.topic == topic);
        self.remove(topic);
        let place = place.unwrap_or(self.lines.len());
        self.lines.insert(place, line);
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
                let cause = e.to_string().lines().collect::<Vec<_>>().join(" ");
                self.tell(topic, format!("{what}: {cause}"));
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

    /// The lines of `other` after these.
    pub(crate) fn append(&mut self, other: Self) {
        self.lines.extend(other.lines);
    }

    /// `text` at the end of the last line, or as the first one.
    pub(crate) fn join(&mut self, topic: Topic, text: &str) {
        match self.lines.last_mut() {
            Some(last) => last.text = format!("{} {text}", last.text),
            None => self.add(topic, text),
        }
    }

    pub(crate) fn remove(&mut self, topic: Topic) {
        self.remove_where(|old| old == topic);
    }

    pub(crate) fn remove_where(&mut self, is_over: impl Fn(Topic) -> bool) {
        self.lines.retain(|line| !is_over(line.topic));
    }

    pub(crate) fn is_told(&self, topic: Topic, text: &str) -> bool {
        let mut lines = self.lines.iter();
        lines.any(|line| line.topic == topic && line.text == text)
    }

    /// Removes all lines; what was closed stays closed.
    pub(crate) fn clear(&mut self) {
        self.lines.clear();
    }

    /// All lines, one below the other.
    #[cfg(test)]
    pub(crate) fn text(&self) -> Option<String> {
        self.text_where(|_| true)
    }

    /// [`Self::text`] of the lines that `is_shown` names.
    pub(crate) fn text_where(&self, is_shown: impl Fn(Topic) -> bool) -> Option<String> {
        let shown = self.lines.iter().filter(|line| is_shown(line.topic));
        let shown: Vec<_> = shown.map(|line| line.text.as_str()).collect();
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

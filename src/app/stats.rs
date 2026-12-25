use super::{
    AccountRequest, EasyHarvest, ListEntry, Load, Message, OvertimeAdjustmentStore, Page, Person,
    Task,
};
use crate::app::Topic;
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::stats::{YearOverview, balance_end, year_overview};
use easy_harvest_core::time::Date;
use easy_harvest_core::typed::{self, DayError};

#[cfg(test)]
mod tests;

// ── The page ────────────────────────────────────────────────────────────────

/// The year the Overtime page shows, and what the last answer said about it. Whether a request
/// runs is not in here: [`EasyHarvest::overtime`] says that too.
pub(crate) struct StatsPageState {
    year: i32,
    figures: Option<YearOverview>,
}

impl StatsPageState {
    pub(super) const fn new(year: i32) -> Self {
        Self {
            year,
            figures: None,
        }
    }

    pub(crate) const fn year(&self) -> i32 {
        self.year
    }
}

// ── Overtime adjustment form ────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub(crate) struct OvertimeAdjustmentForm {
    pub date_input: String,
    pub hours_input: String,
    pub reason_input: String,
    pub error: Option<String>,
}

#[derive(Debug)]
pub(crate) struct ValidatedAdjustment {
    pub date: Date,
    pub hours: f64,
    pub reason: String,
}

/// Why an overtime adjustment form was rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AdjustmentError {
    #[error("Enter a valid date (DD.MM.YYYY).")]
    Date,
    #[error("Date must be in year {expected_year}.")]
    Year { expected_year: i32 },
    #[error("Enter a non-zero number of hours (negative to subtract).")]
    Hours,
    #[error("Enter a reason for the adjustment.")]
    Reason,
}

impl OvertimeAdjustmentForm {
    /// Check the form and return the validated adjustment.
    ///
    /// # Errors
    ///
    /// - A message if the date is not `DD.MM.YYYY` or `YYYY-MM-DD`, if it lies outside `expected_year`, if the hours are not a finite number other than zero, or if the reason is empty.
    pub(crate) fn validate(
        &self,
        expected_year: i32,
    ) -> Result<ValidatedAdjustment, AdjustmentError> {
        // A year of less than four digits is not the expected one either.
        let date = match typed::day_or_iso(&self.date_input) {
            Ok(date) | Err(DayError::ShortYear(date)) => date,
            Err(DayError::NotADay) => return Err(AdjustmentError::Date),
        };
        if date.year() != expected_year {
            return Err(AdjustmentError::Year { expected_year });
        }
        let hours = typed::number(&self.hours_input)
            .filter(|&v| v.is_finite() && v != 0.0)
            .ok_or(AdjustmentError::Hours)?;
        let reason = self.reason_input.trim().to_string();
        if reason.is_empty() {
            return Err(AdjustmentError::Reason);
        }
        Ok(ValidatedAdjustment {
            date,
            hours,
            reason,
        })
    }
}

// ── Stats messages ──────────────────────────────────────────────────────────

/// Why there are no figures of a year.
#[derive(Debug, Clone, thiserror::Error)]
pub(crate) enum YearError {
    /// The pensum history cannot be used; the text says so.
    #[error("{0}")]
    NoHistory(&'static str),
    #[error("{0}")]
    Load(String),
}

#[derive(Debug, Clone)]
pub(crate) enum StatsMsg {
    Refresh,
    YearPrev,
    YearNext,
    Loaded(Result<YearOverview, YearError>),
    // Adjustment form
    ShowAdjForm,
    HideAdjForm,
    AdjDateChanged(String),
    AdjHoursChanged(String),
    AdjReasonChanged(String),
    AdjSubmit,
    AdjDelete(u64),
}

impl EasyHarvest {
    pub(super) fn update_stats(&mut self, msg: StatsMsg) -> Task<Message> {
        match msg {
            StatsMsg::Refresh => self.on_stats_refresh(),

            StatsMsg::YearPrev => self.step_overtime_year(-1),

            StatsMsg::YearNext => self.step_overtime_year(1),

            StatsMsg::Loaded(result) => self.on_stats_loaded(result),

            // ── Adjustment form ─────────────────────────────────────────────
            StatsMsg::ShowAdjForm => self.on_stats_show_adj_form(),

            StatsMsg::HideAdjForm => self.on_stats_hide_adj_form(),

            StatsMsg::AdjDateChanged(v) => self.on_stats_adj_date_changed(v),

            StatsMsg::AdjHoursChanged(v) => self.on_stats_adj_hours_changed(v),

            StatsMsg::AdjReasonChanged(v) => self.on_stats_adj_reason_changed(v),

            StatsMsg::AdjSubmit => self.on_stats_adj_submit(),

            StatsMsg::AdjDelete(id) => self.on_stats_adj_delete(id),
        }
    }

    /// The figures of the Overtime page as they are shown now.
    pub(crate) fn overtime(&self) -> Load<&YearOverview> {
        Load::of(self.stats.figures.as_ref(), self.is_loading(&Page::Stats))
    }

    /// Clears the cached statistics and reloads them.
    pub(super) fn on_stats_refresh(&mut self) -> Task<Message> {
        self.stats.figures = None;
        self.load_stats()
    }

    /// Forgets the figures and the form of the Overtime page; the year stays.
    pub(super) fn empty_overtime(&mut self) {
        self.stats.figures = None;
        self.overtime_adj_form = None;
    }

    /// Shows `year`, with nothing of the year before. The caller loads its statistics.
    pub(super) fn show_overtime_year(&mut self, year: i32) {
        self.stats.year = year;
        self.empty_overtime();
        self.account_requests.reads.stop(AccountRequest::Overtime);
    }

    /// Moves the page by `years` and loads the statistics of that year.
    fn step_overtime_year(&mut self, years: i32) -> Task<Message> {
        self.show_overtime_year(self.stats.year + years);
        self.pensum.close_lists();
        self.load_stats()
    }

    /// Loads the shown year; what is there stays until the answer comes.
    pub(super) fn load_stats(&mut self) -> Task<Message> {
        let year = self.stats.year;
        let as_of = balance_end(year, self.now.date());
        self.load_year_of(
            AccountRequest::Overtime,
            self.year_inputs(self.shown_person(), year),
            move |entries, inputs| {
                let holidays = swiss_public_holidays(year);
                year_overview(inputs.balance_input(entries, &holidays, as_of))
            },
            |result| Message::Stats(StatsMsg::Loaded(result)),
        )
    }

    /// Shows the loaded statistics. After a failure those of the last answer stay.
    fn on_stats_loaded(&mut self, result: Result<YearOverview, YearError>) -> Task<Message> {
        // The banner has the notice about the history already, or gets it as it is elsewhere.
        if let (Err(YearError::NoHistory(_)), Some(notice)) = (&result, self.history_notice()) {
            self.notices.add(Topic::History, notice);
            return Task::none();
        }
        self.note_outcome(Topic::Overtime, "Could not load the overtime", &result);
        if let Ok(figures) = result {
            self.stats.figures = Some(figures);
        }
        Task::none()
    }

    fn on_stats_show_adj_form(&mut self) -> Task<Message> {
        self.overtime_adj_form = Some(OvertimeAdjustmentForm::default());
        Task::none()
    }

    fn on_stats_hide_adj_form(&mut self) -> Task<Message> {
        self.overtime_adj_form = None;
        Task::none()
    }

    fn on_stats_adj_date_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.overtime_adj_form {
            f.date_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn on_stats_adj_hours_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.overtime_adj_form {
            f.hours_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn on_stats_adj_reason_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.overtime_adj_form {
            f.reason_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn change_adjustments(&mut self, change: impl FnOnce(&mut OvertimeAdjustmentStore)) -> bool {
        let line = (Topic::Adjustments, "Failed to save adjustments");
        self.change_store(|app| &mut app.overtime_adjustments, line, change)
    }

    /// Saves a new overtime adjustment and refreshes the statistics; the form closes with the save.
    /// One of a past year calculates the years after it again.
    fn on_stats_adj_submit(&mut self) -> Task<Message> {
        let Some(form) = &self.overtime_adj_form else {
            return Task::none();
        };

        let validated = match form.validate(self.stats.year) {
            Ok(v) => v,
            Err(e) => {
                if let Some(f) = &mut self.overtime_adj_form {
                    f.error = Some(e.to_string());
                }
                return Task::none();
            }
        };

        let year = self.stats.year;
        let Some(before) = self.stale_adjusted_year(Person::Own, year) else {
            return Task::none();
        };
        if !self.change_adjustments(|adjustments| {
            adjustments.add(validated.date, validated.hours, validated.reason);
        }) {
            self.take_back(before);
            return Task::none();
        }
        self.overtime_adj_form = None;
        self.follow_adjusted_year(Person::Own, year, Message::Stats(StatsMsg::Refresh))
    }

    /// Deletes the overtime adjustment and refreshes the statistics.
    /// One of a past year calculates the years after it again.
    fn on_stats_adj_delete(&mut self, id: u64) -> Task<Message> {
        self.close_delete_question(Person::Own, ListEntry::Adjustment(id));
        let year = self.stats.year;
        let Some(before) = self.stale_adjusted_year(Person::Own, year) else {
            return Task::none();
        };
        if !self.change_adjustments(|adjustments| adjustments.remove(year, id)) {
            self.take_back(before);
            return Task::none();
        }
        self.follow_adjusted_year(Person::Own, year, Message::Stats(StatsMsg::Refresh))
    }
}

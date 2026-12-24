use super::startup::append_banner_once;
use super::{EasyHarvest, HolidayStats, ListEntry, Message, Page, Person, Task, YearBalance};
use easy_harvest_core::time::Date;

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
        let date = Date::parse_swiss(self.date_input.trim())
            .or_else(|| Date::parse_iso(self.date_input.trim()))
            .ok_or(AdjustmentError::Date)?;
        if date.year() != expected_year {
            return Err(AdjustmentError::Year { expected_year });
        }
        let hours: f64 = self
            .hours_input
            .replace(',', ".")
            .parse()
            .ok()
            .filter(|&v: &f64| v.is_finite() && v != 0.0)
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

#[derive(Debug, Clone)]
pub(crate) enum StatsMsg {
    Refresh,
    YearPrev,
    YearNext,
    Loaded(
        u64,
        Result<
            (
                YearBalance,
                HolidayStats,
                Vec<easy_harvest_core::stats::MonthSummary>,
            ),
            String,
        >,
    ),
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

            StatsMsg::Loaded(r#gen, result) => self.on_stats_loaded(r#gen, result),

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

    /// Clears the cached statistics and reloads them.
    pub(super) fn on_stats_refresh(&mut self) -> Task<Message> {
        self.loading = self.client.is_some();
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.stats_gen += 1;
        self.load_stats_task()
    }

    /// Shows `year`, with nothing of the year before. The caller loads its statistics.
    pub(super) fn show_overtime_year(&mut self, year: i32) {
        self.overtime_year = year;
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.overtime_adj_form = None;
        self.stats_gen += 1;
    }

    /// Moves the page by `years` and loads the statistics of that year.
    fn step_overtime_year(&mut self, years: i32) -> Task<Message> {
        self.show_overtime_year(self.overtime_year + years);
        self.pensum.close_lists();
        if self.client.is_some() {
            self.loading = true;
            self.load_stats_task()
        } else {
            Task::none()
        }
    }

    /// Shows the loaded statistics.
    fn on_stats_loaded(
        &mut self,
        r#gen: u64,
        result: Result<
            (
                YearBalance,
                HolidayStats,
                Vec<easy_harvest_core::stats::MonthSummary>,
            ),
            String,
        >,
    ) -> Task<Message> {
        if r#gen != self.stats_gen {
            return Task::none();
        }
        self.end_loading(&Page::Stats);
        // The banner has the notice about the history already, or gets it as it is elsewhere.
        if let (Err(e), Some(notice)) = (&result, self.history_notice())
            && e == notice
        {
            append_banner_once(&mut self.error_banner, notice);
            return Task::none();
        }
        self.note_outcome("Could not load the overtime", &result);
        if let Ok((balance, holidays, months)) = result {
            self.year_balance = Some(balance);
            self.holiday_stats = Some(holidays);
            self.month_summaries = Some(months);
        }
        Task::none()
    }

    fn on_stats_show_adj_form(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        self.overtime_adj_form = Some(OvertimeAdjustmentForm::default());
        Task::none()
    }

    fn on_stats_hide_adj_form(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        self.overtime_adj_form = None;
        Task::none()
    }

    fn on_stats_adj_date_changed(&mut self, v: String) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(f) = &mut self.overtime_adj_form {
            f.date_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn on_stats_adj_hours_changed(&mut self, v: String) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(f) = &mut self.overtime_adj_form {
            f.hours_input = v;
            f.error = None;
        }
        Task::none()
    }

    fn on_stats_adj_reason_changed(&mut self, v: String) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(f) = &mut self.overtime_adj_form {
            f.reason_input = v;
            f.error = None;
        }
        Task::none()
    }

    /// Saves a new overtime adjustment, undoing it if the save fails, and refreshes the statistics.
    /// One of a past year calculates the years after it again.
    fn on_stats_adj_submit(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(form) = &self.overtime_adj_form else {
            return Task::none();
        };

        let validated = match form.validate(self.overtime_year) {
            Ok(v) => v,
            Err(e) => {
                if let Some(f) = &mut self.overtime_adj_form {
                    f.error = Some(e.to_string());
                }
                return Task::none();
            }
        };

        let year = self.overtime_year;
        if !self.mark_adjusted_year(Person::Own, year) {
            return Task::none();
        }
        let id = self.overtime_adjustments.next_id;
        self.overtime_adjustments.next_id += 1;
        self.overtime_adjustments.adjustments_for_mut(year).push(
            easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment {
                id,
                date: validated.date.iso(),
                hours: validated.hours,
                reason: validated.reason,
            },
        );
        let saved = super::stores::save_store(
            &mut self.overtime_adjustments,
            &self.settings.data_dir,
            &mut self.error_banner,
        );
        self.note_outcome("Failed to save adjustments", &saved);
        if saved.is_err() {
            // Roll back the in-memory change so displayed data matches disk,
            // and leave the form open so the user can retry.
            self.overtime_adjustments
                .adjustments_for_mut(year)
                .retain(|a| a.id != id);
            self.overtime_adjustments.next_id -= 1;
            return Task::none();
        }
        self.overtime_adj_form = None;
        self.follow_adjusted_year(Person::Own, year, Message::Stats(StatsMsg::Refresh))
    }

    /// Deletes the overtime adjustment, restoring it if the save fails, and refreshes the statistics.
    /// One of a past year calculates the years after it again.
    fn on_stats_adj_delete(&mut self, id: u64) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        self.close_delete_question(Person::Own, ListEntry::Adjustment(id));
        let year = self.overtime_year;
        if !self.mark_adjusted_year(Person::Own, year) {
            return Task::none();
        }
        // Stash the item before removing it so we can roll back on save failure.
        let removed: Vec<_> = self
            .overtime_adjustments
            .adjustments_for(year)
            .iter()
            .filter(|a| a.id == id)
            .cloned()
            .collect();
        self.overtime_adjustments
            .adjustments_for_mut(year)
            .retain(|a| a.id != id);
        let saved = super::stores::save_store(
            &mut self.overtime_adjustments,
            &self.settings.data_dir,
            &mut self.error_banner,
        );
        self.note_outcome("Failed to save adjustments", &saved);
        if saved.is_err() {
            // Roll back so displayed data matches disk.
            self.overtime_adjustments
                .adjustments_for_mut(year)
                .extend(removed);
            return Task::none();
        }
        self.follow_adjusted_year(Person::Own, year, Message::Stats(StatsMsg::Refresh))
    }
}

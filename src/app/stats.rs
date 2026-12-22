use super::{EasyHarvest, HolidayStats, Message, Task, YearBalance};
use easy_harvest_core::time::Date;

// ── Overtime adjustment form ────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct OvertimeAdjustmentForm {
    pub date_input: String,
    pub hours_input: String,
    pub reason_input: String,
    pub error: Option<String>,
}

#[derive(Debug)]
pub struct ValidatedAdjustment {
    pub date: Date,
    pub hours: f64,
    pub reason: String,
}

/// Why an overtime adjustment form was rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub enum AdjustmentError {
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
    pub fn validate(&self, expected_year: i32) -> Result<ValidatedAdjustment, AdjustmentError> {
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
pub enum StatsMsg {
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

            StatsMsg::YearPrev => self.on_stats_year_prev(),

            StatsMsg::YearNext => self.on_stats_year_next(),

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
    fn on_stats_refresh(&mut self) -> Task<Message> {
        self.loading = self.client.is_some();
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.stats_gen += 1;
        self.load_stats_task()
    }

    /// Steps to the previous year and reloads the statistics.
    fn on_stats_year_prev(&mut self) -> Task<Message> {
        self.overtime_year -= 1;
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.overtime_adj_form = None;
        if self.client.is_some() {
            self.loading = true;
            self.stats_gen += 1;
            self.load_stats_task()
        } else {
            Task::none()
        }
    }

    /// Steps to the next year and reloads the statistics.
    fn on_stats_year_next(&mut self) -> Task<Message> {
        self.overtime_year += 1;
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.overtime_adj_form = None;
        if self.client.is_some() {
            self.loading = true;
            self.stats_gen += 1;
            self.load_stats_task()
        } else {
            Task::none()
        }
    }

    /// Stores the statistics and saves the next year's carryover if it is missing, never while impersonating.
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
        self.loading = false;
        match result {
            Ok((balance, holidays, months)) => {
                self.year_balance = Some(balance);
                self.holiday_stats = Some(holidays);
                self.month_summaries = Some(months);
                // Persist derived carryover into settings.json so the next year
                // picks it up automatically.  Past years are immutable so this
                // only needs to run once; existing (manual) entries are preserved.
                // Skip entirely while impersonating: the loaded balance/holidays are
                // the impersonated member's, not the lead's, and must never be written
                // into the lead's own settings.json.
                // Without a first work day the year may hold months before the
                // employment, so its balance is only shown.
                let year = self.overtime_year;
                let after_employment = self
                    .settings
                    .first_work_day
                    .is_some_and(|d| year >= d.year());
                if self.impersonating.is_none() && year < self.now.date().year() && after_employment
                {
                    let next = year + 1;
                    if !self.settings.carryover.contains_key(&next)
                        && let (Some(bal), Some(hols)) = (&self.year_balance, &self.holiday_stats)
                    {
                        let epd = self.settings.expected_hours_per_day();
                        self.settings.carryover.insert(
                            next,
                            easy_harvest_core::holidays::YearCarryover {
                                overtime_hours: bal.total_balance,
                                holiday_hours: hols.days_remaining * epd,
                                ..Default::default()
                            },
                        );
                        self.save_settings_or_warn();
                    }
                }
            }
            Err(e) => self.error_banner = Some(e),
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
        if let Err(e) = super::stores::save_store(
            &mut self.overtime_adjustments,
            &self.settings.data_dir,
            &mut self.error_banner,
        ) {
            // Roll back the in-memory change so displayed data matches disk,
            // and leave the form open so the user can retry.
            self.overtime_adjustments
                .adjustments_for_mut(year)
                .retain(|a| a.id != id);
            self.overtime_adjustments.next_id -= 1;
            self.error_banner = Some(format!("Failed to save adjustments: {e}"));
            return Task::none();
        }
        self.overtime_adj_form = None;

        Task::done(Message::Stats(StatsMsg::Refresh))
    }

    /// Deletes the overtime adjustment, restoring it if the save fails, and refreshes the statistics.
    fn on_stats_adj_delete(&mut self, id: u64) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let year = self.overtime_year;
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
        if let Err(e) = super::stores::save_store(
            &mut self.overtime_adjustments,
            &self.settings.data_dir,
            &mut self.error_banner,
        ) {
            // Roll back so displayed data matches disk.
            self.overtime_adjustments
                .adjustments_for_mut(year)
                .extend(removed);
            self.error_banner = Some(format!("Failed to save adjustments: {e}"));
            return Task::none();
        }
        // Refresh stats to reflect the deletion
        Task::done(Message::Stats(StatsMsg::Refresh))
    }
}

//! The work profile in the settings form.

use super::EasyHarvest;
use easy_harvest_core::time::Date;

/// Format an f64 for display in numeric fields: one decimal, trailing zeros stripped.
pub(super) fn field_text(v: f64) -> String {
    let s = format!("{v:.1}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl EasyHarvest {
    /// Shows the saved profile in the settings form.
    pub(super) fn fill_profile_form(&mut self) {
        let form = &mut self.settings_form;
        form.weekly_hours_input = field_text(self.settings.total_weekly_hours);
        form.percentage_input = field_text(self.settings.work_percentage * 100.0);
        form.holidays_input = self.settings.total_holiday_days_per_year.to_string();
        form.first_work_day_input = self.settings.first_work_day.map_or_default(Date::swiss);
    }
}

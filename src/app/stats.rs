use super::{AccountRequest, EasyHarvest, Load, Message, Page, Person, Task};
use crate::app::Topic;
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::stats::{YearOverview, balance_end, year_overview};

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
}

impl EasyHarvest {
    pub(super) fn update_stats(&mut self, msg: StatsMsg) -> Task<Message> {
        match msg {
            StatsMsg::Refresh => {
                self.read_past_years_again(self.shown_person());
                self.on_stats_refresh()
            }

            StatsMsg::YearPrev => self.step_overtime_year(-1),

            StatsMsg::YearNext => self.step_overtime_year(1),

            StatsMsg::Loaded(result) => self.on_stats_loaded(result),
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
        self.adjustment_forms.remove(&Person::Own);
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
            (self.shown_person(), year),
            move |entries, inputs| {
                let holidays = swiss_public_holidays(year);
                year_overview(inputs.balance_input(&BookedHours::of(entries), &holidays, as_of))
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
}

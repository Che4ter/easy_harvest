use super::account::Wait;
use super::booked_hours::YearBookings;
use super::{AccountRequest, EasyHarvest, Load, Message, Page, Person, Task};
use crate::app::Topic;
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::stats::{YearOverview, balance_end, year_overview};

// ── The page ────────────────────────────────────────────────────────────────

/// The year the Overtime page shows, and what the last answer said about it. Whether a request
/// runs is not in here, and what follows from the bookings neither: see [`EasyHarvest::overtime`].
pub(crate) struct StatsPageState {
    year: i32,
    booked: Option<YearBookings>,
    /// `booked` are of another day, or the last answer failed.
    pub(super) stale: bool,
}

impl StatsPageState {
    pub(super) const fn new(year: i32) -> Self {
        Self {
            year,
            booked: None,
            stale: false,
        }
    }

    pub(crate) const fn year(&self) -> i32 {
        self.year
    }
}

// ── Stats messages ──────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) enum StatsMsg {
    Refresh,
    YearPrev,
    YearNext,
    Loaded(Result<YearBookings, String>),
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

    /// The figures of the Overtime page as they are shown now, up to the day the bookings are of.
    pub(crate) fn overtime(&self) -> Load<YearOverview> {
        let year = self.stats.year;
        let booked = Load::of(self.stats.booked.as_ref(), self.is_loading(&Page::Stats));
        booked.and_then(|booked| {
            let holidays = swiss_public_holidays(year);
            let as_of = balance_end(year, booked.count_until(self.now.date()));
            self.year_of(self.shown_person(), year)
                .map(|facts| year_overview(facts.balance_input(&booked.hours, &holidays, as_of)))
        })
    }

    /// Forgets the bookings of the page and loads them again.
    pub(super) fn on_stats_refresh(&mut self) -> Task<Message> {
        self.stats.booked = None;
        self.load_stats()
    }

    /// Forgets the bookings and the form of the Overtime page; the year stays.
    pub(super) fn empty_overtime(&mut self) {
        self.stats.booked = None;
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
        self.stats.stale = false;
        let (year, today) = (self.stats.year, self.now.date());
        self.load_year_of(
            (AccountRequest::Overtime, Wait::Shown),
            (self.shown_person(), year),
            move |entries| YearBookings::new(year, BookedHours::of(&entries), today),
            |result| Message::Stats(StatsMsg::Loaded(result)),
        )
    }

    /// Keeps the loaded bookings. After a failure those of the last answer stay.
    fn on_stats_loaded(&mut self, result: Result<YearBookings, String>) -> Task<Message> {
        // Without the history they are of no use, and the page has an empty banner.
        if let Some(notice) = self.history_notice() {
            self.notices.add(Topic::History, notice);
        } else {
            self.note_outcome(Topic::Overtime, "Could not load the overtime", &result);
        }
        match result {
            Ok(booked) => self.stats.booked = Some(booked),
            Err(_) => self.stats.stale = true,
        }
        Task::none()
    }
}

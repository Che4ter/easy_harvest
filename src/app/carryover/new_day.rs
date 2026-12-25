//! The carryover jobs of a new day while the app runs.

use crate::app::{EasyHarvest, Message, Task};
use easy_harvest_core::time::Timestamp;

/// How long after the jobs of a new day those that failed are tried once more. The first message of
/// a day often comes from a computer that wakes up, and its network needs a moment.
const SECOND_TRY_SECS: i64 = 5 * 60;

impl EasyHarvest {
    /// After the date moved forward: the jobs of everyone, as at a start, because the app may not
    /// start again for weeks. They count what was booked late for last year.
    pub(in crate::app) fn start_jobs_of_new_day(&mut self) -> Task<Message> {
        if self.harvest_user_id.is_none() {
            return Task::none();
        }
        self.carryover_jobs.new_day_at = Some(self.now_stamp);
        self.by_clock(Self::start_carryover_jobs)
    }

    /// On the clock tick: tries the jobs of a new day that failed once more.
    pub(in crate::app) fn try_failed_jobs_again(&mut self) -> Task<Message> {
        let now = self.now_stamp;
        let jobs = &mut self.carryover_jobs;
        // After the clock was set back the wait begins again: the jobs may still run.
        jobs.new_day_at = jobs.new_day_at.map(|at| at.min(now));
        let is_due = |at: &mut Timestamp| now.seconds_since(*at) >= SECOND_TRY_SECS;
        if jobs.new_day_at.take_if(is_due).is_none() {
            return Task::none();
        }
        let failed = jobs.failed.clone();
        self.start_carryover_jobs_of(|who| failed.contains(who))
    }
}

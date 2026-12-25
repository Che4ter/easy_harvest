//! The carryover from year to year, for the user and the team members: one job per person reads
//! all years it needs in one task, and its answer replaces them together. Results are kept in the
//! pensum history; the settings and the team get a copy.

use crate::app::Topic;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use tokio::sync::Semaphore;

use super::pensum::{
    AdjustmentsFile, Arrived, HistoryBefore, HistorySaveError, entry_mut, is_same, old_carryover,
    remove_before_start, stale_from, stale_years_of, start_over, typed_years,
};
use super::person::YearInputs;
use super::tasks::load_year;
use super::{EasyHarvest, HarvestClient, ListEntry, Message, Page, Person, Task};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::{CalculatedWith, ComputedCarryover, PersonPensum};
use easy_harvest_core::time::{Date, Timestamp};
use easy_harvest_harvest::client::HarvestError;
use easy_harvest_store::{NotTakenOver, Tracked};

mod new_day;
#[cfg(test)]
pub(super) mod tests;

/// How the banner for the user ends, after the cause.
const OWN_CARRYOVER_FAILED: &str = ", so your balance is not complete. The app tries again later.";

/// The banner for team members; one line for all of them, since one cause fails them all.
const TEAM_CARRYOVER_FAILED: &str = "The carryover of some team members could not be updated, so their balances are not complete. The app tries again later.";

/// How long after the first start with a history the file with the adjustments may still be on its way.
const DAYS_FOR_ADJUSTMENTS: i64 = 7;

/// Whether a job runs again when the history changed on another computer meanwhile. Only once per
/// answer, so two computers never keep each other busy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    Once,
    Never,
}

#[derive(Debug)]
struct Job {
    number: u64,
    repeat: Repeat,
    /// It replaces years that are known to be wrong.
    is_correction: bool,
    /// Dropping it stops the requests.
    _requests: iced::task::Handle,
}

/// The carryover jobs on their way, at most one per person.
#[derive(Debug)]
pub(super) struct CarryoverJobs {
    /// Only goes up, so an answer never matches a later job.
    pub(super) last_number: u64,
    running: HashMap<Person, Job>,
    /// Whose last job failed or could not be saved; it is tried again on the next day.
    failed: HashSet<Person>,
    /// When the jobs of a new day started, until those that failed got their second try.
    new_day_at: Option<Timestamp>,
    /// Members are calculated one after the other: Harvest allows 100 requests in 15 seconds, and
    /// a team has many years to load.
    team_turn: Arc<Semaphore>,
}

impl Default for CarryoverJobs {
    fn default() -> Self {
        Self {
            last_number: 0,
            running: HashMap::new(),
            failed: HashSet::new(),
            new_day_at: None,
            team_turn: Arc::new(Semaphore::new(1)),
        }
    }
}

impl CarryoverJobs {
    /// Stops the job of `who`; its answer is dropped.
    pub(super) fn stop(&mut self, who: Person) {
        self.running.remove(&who);
    }

    /// Stops every job and forgets the failed ones.
    pub(super) fn stop_all(&mut self) {
        self.running.clear();
        self.failed.clear();
        self.new_day_at = None;
    }

    /// The job this answer belongs to, `None` for one that was stopped or replaced.
    fn finish(&mut self, who: Person, number: u64) -> Option<Job> {
        let is_current = self.running.get(&who)?.number == number;
        is_current.then(|| self.running.remove(&who)).flatten()
    }
}

/// Whether both hold the same years with the same values, up to rounding.
fn is_same_carryover(
    a: &BTreeMap<i32, ComputedCarryover>,
    b: &BTreeMap<i32, ComputedCarryover>,
) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|((year, a), (other_year, b))| {
            year == other_year
                && is_same(a.vacation_days, b.vacation_days)
                && is_same(a.overtime_hours, b.overtime_hours)
        })
}

/// The bookings of a past year did not come, so nothing can be carried into `next`.
#[derive(Debug, thiserror::Error)]
#[error(
    "The carryover into {next} could not be calculated ({})",
    super::without_full_stop(&.source.to_string())
)]
pub(super) struct YearNotLoaded {
    next: i32,
    pub(super) source: HarvestError,
}

/// Loads `years`, which are in order, one after the other and returns what each hands over to the
/// next one. A year continues from the result of the one before it.
///
/// # Errors
///
/// - [`YearNotLoaded`] for the first year whose bookings Harvest does not return.
pub(super) async fn compute_years(
    client: &HarvestClient,
    user_id: i64,
    years: Vec<(YearInputs, CalculatedWith)>,
    today: Date,
) -> Result<BTreeMap<i32, ComputedCarryover>, YearNotLoaded> {
    let mut computed = BTreeMap::<i32, ComputedCarryover>::new();
    for (mut inputs, mut calculated_with) in years {
        if let Some(before) = computed.get(&inputs.year) {
            inputs.carried = before.into();
        }
        calculated_with.carried = Some(inputs.carried);
        let next = inputs.year + 1;
        let (balance, holidays) = load_year(client, user_id, &inputs, today)
            .await
            .map_err(|source| YearNotLoaded { next, source })?;
        let result = ComputedCarryover {
            vacation_days: holidays.days_remaining,
            overtime_hours: balance.total_balance,
            adopted: false,
            vacation_days_per_year: Some(inputs.holiday_days_per_year),
            stale: false,
            calculated_with: Some(calculated_with),
        };
        computed.insert(next, result);
    }
    Ok(computed)
}

/// Removes the carryovers of zero that were taken over from the old fields, except the one of the
/// first work year, which is zero by definition.
pub(super) fn remove_adopted_zeros(person: &mut PersonPensum, first_work_day: Option<Date>) {
    // Without a first work day nothing would calculate them again.
    let Some(first_work_day) = first_work_day else {
        return;
    };
    person.carryover.retain(|&year, computed| {
        year == first_work_day.year()
            || !computed.adopted
            || computed.overtime_hours != 0.0
            || computed.vacation_days != 0.0
    });
}

/// The user's adjustments as a look into a folder finds them; the error says why there are none.
#[derive(Debug, Clone)]
pub(super) struct FoundAdjustments(Result<Tracked<OvertimeAdjustmentStore>, NoAdjustments>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoAdjustments {
    Missing,
    /// The file is there, but cannot be used now.
    Unusable,
}

impl FoundAdjustments {
    /// Reads those in `data_dir`, without writing anything.
    pub(super) fn read(data_dir: &Path) -> Self {
        let mut found = Tracked::<OvertimeAdjustmentStore>::default();
        let read = found.take_over(data_dir).map_err(|e| NoAdjustments::of(&e));
        Self(read.map(|()| found))
    }

    pub(super) const fn missing() -> Self {
        Self(Err(NoAdjustments::Missing))
    }
}

impl NoAdjustments {
    fn of(e: &NotTakenOver) -> Self {
        tracing::debug!(error = %e, "the adjustments were not taken over");
        if matches!(e, NotTakenOver::Missing) {
            Self::Missing
        } else {
            Self::Unusable
        }
    }
}

impl EasyHarvest {
    /// Whether years of `who` that are known to be wrong are being calculated.
    pub(crate) fn is_carryover_updating(&self, who: Person) -> bool {
        self.carryover_jobs
            .running
            .get(&who)
            .is_some_and(|job| job.is_correction)
    }

    /// Says that the carryover of `who` is known to be wrong; the figures shown are the old ones
    /// until a job has replaced them.
    pub(crate) fn carryover_note(&self, who: Person) -> Option<&'static str> {
        if self.is_carryover_updating(who) {
            return Some("Carryover is being updated");
        }
        let is_running = self.carryover_jobs.running.contains_key(&who);
        (!is_running && self.outdated_from(who).is_some()).then_some("Carryover is not up to date")
    }

    /// Notes and says that the years of `who` could not be calculated or saved; nothing was stored,
    /// so the next day and the next start try again.
    fn carryover_failed(&mut self, who: Person, cause: &str) {
        self.carryover_jobs.failed.insert(who);
        match who {
            Person::Own => {
                let line = format!("{cause}{OWN_CARRYOVER_FAILED}");
                self.notices.tell(Topic::OwnCarryover, line);
            }
            Person::Member(_) => {
                self.notices
                    .add(Topic::TeamCarryover, TEAM_CARRYOVER_FAILED);
            }
        }
        self.notices.hide_closed();
    }

    /// Forgets the last failure of `who` with its line in the banner. The one line of the team
    /// stays while another member still has a failure.
    pub(super) fn settle_carryover(&mut self, who: Person) {
        let failed = &mut self.carryover_jobs.failed;
        failed.remove(&who);
        match who {
            Person::Own => {
                self.notices.remove(Topic::OwnCarryover);
                self.notices.forget_closed(Topic::OwnCarryover);
            }
            Person::Member(_) if failed.iter().all(|who| *who == Person::Own) => {
                self.notices.remove(Topic::TeamCarryover);
                self.notices.forget_closed(Topic::TeamCarryover);
            }
            Person::Member(_) => {}
        }
    }

    /// Once per data folder, before the first job: versions before 1.14 stored a zero for a year
    /// whose request failed, which looks like a calculated zero. Such years are removed here, so
    /// the job calculates them again.
    pub(super) fn recheck_zero_carryovers(&mut self) {
        if self.settings.zero_carryovers_checked.is_some() || !self.can_change_carryover() {
            return;
        }
        let mut starts = vec![(Person::Own, self.settings.first_work_day)];
        let members = self.team_settings.members.iter();
        starts.extend(members.map(|m| (Person::Member(m.harvest_user_id), m.first_work_day)));
        let saved = self.change_history_or_warn(|history| {
            for (who, first_work_day) in starts {
                if let Some(person) = entry_mut(history, who) {
                    remove_adopted_zeros(person, first_work_day);
                }
            }
        });
        if !saved {
            return;
        }
        self.settings.zero_carryovers_checked = Some(self.now.date());
        self.mark_old_fields_unsaved(Person::Own);
        self.copy_pensum_to_old_fields();
    }

    /// Recalculate All: calculates every year of `who` again. The old values stay until then.
    pub(super) fn on_carryover_reset(&mut self, who: Person) -> Task<Message> {
        let is_known = self.can_change_carryover();
        let saved = self.by_user().change_history_with_files(|history, files| {
            if is_known {
                start_over(history, who, files);
            }
        });
        if self.warn_history_not_saved(saved).is_none() {
            return Task::none();
        }
        if who == Person::Own {
            self.forget_not_counted();
        }
        self.start_carryover_job(who)
    }

    /// Before an adjustment of `who` in the past `year` is changed: the results after it are stale,
    /// also those whose note says nothing of adjustments. Returns what [`Self::take_back`] needs
    /// when the adjustment cannot be saved, `None` when this could not, and the banner says why.
    pub(super) fn stale_adjusted_year(&mut self, who: Person, year: i32) -> Option<HistoryBefore> {
        if year >= self.now.date().year() {
            return Some(HistoryBefore::default());
        }
        let saved = self
            .by_user()
            .change_history_with_files(|history, _| stale_years_of(history, who, Some(year)));
        self.warn_history_not_saved(saved)
    }

    /// After that change was saved: calculates the years after a past one again and sends
    /// `refresh` to the page.
    pub(super) fn follow_adjusted_year(
        &mut self,
        who: Person,
        year: i32,
        refresh: Message,
    ) -> Task<Message> {
        let job = if year < self.now.date().year() {
            self.start_carryover_job(who)
        } else {
            Task::none()
        };
        Task::batch([Task::done(refresh), job])
    }

    /// Takes over the user's adjustments that another computer changed. Without an adjustment there
    /// is no file, which looks as if it were still being synced: after a week there is none.
    pub(super) fn take_over_own_adjustments(&mut self) -> AdjustmentsFile {
        let data_dir = &self.settings.data_dir;
        let read = self.overtime_adjustments.take_over(data_dir);
        self.adjustments_file(read.map_err(|e| NoAdjustments::of(&e)))
    }

    /// Uses the adjustments a look has `found` in the place of those in memory.
    pub(super) fn use_adjustments(&mut self, found: FoundAdjustments) -> AdjustmentsFile {
        let read = found.0.map(|found| self.overtime_adjustments = found);
        if read.is_err() {
            self.overtime_adjustments = Tracked::default();
        }
        self.adjustments_file(read)
    }

    fn adjustments_file(&self, read: Result<(), NoAdjustments>) -> AdjustmentsFile {
        let since = self.settings.pensum_history_since;
        let days = since.map_or(0, |since| since.days_until(self.now.date()));
        match read {
            Ok(()) => AdjustmentsFile::Read,
            // Without the folder, nothing says what is in it.
            Err(NoAdjustments::Missing)
                if days >= DAYS_FOR_ADJUSTMENTS && self.settings.data_dir.is_dir() =>
            {
                AdjustmentsFile::Gone
            }
            Err(NoAdjustments::Missing | NoAdjustments::Unusable) => AdjustmentsFile::Unknown,
        }
    }

    /// Takes over what the years of `who` are calculated from, so that a job counts what another
    /// computer changed.
    fn take_over_files_of(&mut self, who: Person) {
        let is_own = who == Person::Own;
        // The full-time week of the members is there too.
        self.pensum.read.settings = self.take_over_settings();
        if is_own {
            self.pensum.read.adjustments = self.take_over_own_adjustments();
        } else {
            self.pensum.read.team = self.take_over_team();
        }
    }

    /// The old field with the carryovers of `who`; `None` for a member who does not exist.
    fn old_carryover_mut(&mut self, who: Person) -> Option<&mut BTreeMap<i32, YearCarryover>> {
        match who {
            Person::Own => Some(&mut self.settings.carryover),
            Person::Member(id) => Some(&mut self.team_settings.member_mut(id)?.carryover),
        }
    }

    /// Removes the carryover into `year`, typed or computed, and calculates it and the years
    /// after it again. When one of the two files cannot be saved, it stays in both.
    pub(super) fn on_carryover_delete(&mut self, who: Person, year: i32) -> Task<Message> {
        let saved = self.by_user().change_history_with_files(|history, _| {
            if let Some(person) = entry_mut(history, who) {
                person.carryover.remove(&year);
                if let Some(typed) = person.typed_vacation.get_mut(&year) {
                    typed.overtime_hours = None;
                }
                stale_from(person, Some(year));
            }
        });
        self.close_delete_question(who, ListEntry::Carryover(year));
        let Some(before) = self.warn_history_not_saved(saved) else {
            return Task::none();
        };
        let mut old_before = None;
        if let Some(old) = self.old_carryover_mut(who) {
            old_before = Some(old.clone());
            old.remove(&year);
        }
        if !self.save_old_fields_of(who) {
            if let (Some(old), Some(before)) = (self.old_carryover_mut(who), old_before) {
                *old = before;
            }
            self.take_back(before);
            self.recompute_vacation_summary();
            return Task::none();
        }
        let days = self.person_pensum(who).map(|p| &p.typed_vacation);
        let has_days = days.is_some_and(|days| days.contains_key(&year));
        let old = old_carryover(who, &self.settings, &self.team_settings);
        let is_typed = old.is_some_and(|(_, old)| typed_years(old).contains(&year));
        // An entry needs its days: one that is still in the file at the next start, and one that
        // another computer has just typed, which the save took over.
        if has_days && !is_typed {
            self.change_history_or_warn(|history| {
                if let Some(person) = entry_mut(history, who) {
                    person.typed_vacation.remove(&year);
                }
            });
        }
        self.recompute_vacation_summary();
        self.start_carryover_job(who)
    }

    /// Sets the first work day the user typed for a member and calculates their carryovers again
    /// when it is another one. When one of the two files cannot be saved, the day stays only in its
    /// field.
    pub(super) fn set_member_first_work_day(
        &mut self,
        id: i64,
        date: Option<Date>,
    ) -> Task<Message> {
        let Some(member) = self.team_settings.member(id).cloned() else {
            return Task::none();
        };
        if member.first_work_day != date {
            self.by_user();
        }
        let Some(before) = self.enter_first_work_day(id, date) else {
            return Task::none();
        };
        if !self.save_old_fields_of(Person::Member(id)) {
            if let Some(entered) = self.team_settings.member_mut(id) {
                *entered = member;
            }
            self.take_back(before);
            return Task::none();
        }
        self.team.first_work_day_inputs.remove(&id);
        self.start_carryover_job(Person::Member(id))
    }

    /// [`Self::set_member_first_work_day`] for the day found in Harvest. The app has learned it: it
    /// stays in memory when the team cannot be saved, and what the user is typing in its field.
    pub(super) fn learn_member_first_work_day(&mut self, id: i64, date: Date) -> Task<Message> {
        if self.enter_first_work_day(id, Some(date)).is_none() {
            return Task::none();
        }
        self.save_old_fields_of(Person::Member(id));
        self.start_carryover_job(Person::Member(id))
    }

    /// Puts a member's first work day into the team in memory and saves the history that goes with
    /// it. Returns what [`Self::take_back`] needs, `None` when that could not be saved; the day is
    /// as before then.
    fn enter_first_work_day(&mut self, id: i64, date: Option<Date>) -> Option<HistoryBefore> {
        let member = self.team_settings.member_mut(id)?;
        let before = std::mem::replace(&mut member.first_work_day, date);
        if before == date {
            return Some(HistoryBefore::default());
        }
        let saved = self.change_history_with_files(|history, files| {
            remove_before_start(history, Person::Member(id), files);
        });
        let saved = self.warn_history_not_saved(saved);
        if saved.is_none()
            && let Some(member) = self.team_settings.member_mut(id)
        {
            member.first_work_day = before;
        }
        saved
    }

    /// Starts the job of the user and, in team lead mode, of every member; for the time when the
    /// user is known.
    pub(super) fn start_carryover_jobs(&mut self) -> Task<Message> {
        self.recheck_zero_carryovers();
        self.start_carryover_jobs_of(|_| true)
    }

    /// Starts the jobs that are due after what `arrived`; after a late history those of a start.
    pub(super) fn start_due_carryover_jobs(&mut self, arrived: &Arrived) -> Task<Message> {
        if self.harvest_user_id.is_none() {
            return Task::none();
        }
        if arrived.is_first_history {
            return self.start_carryover_jobs();
        }
        let due = self.due_carryover_jobs(arrived);
        self.start_carryover_jobs_of(|who| due.contains(who))
    }

    /// Those who have an outdated year or miss one, unless their job runs already or the last one
    /// failed today; those who are outdated or joined by what `arrived` in any case.
    fn due_carryover_jobs(&self, arrived: &Arrived) -> Vec<Person> {
        let members = self.team_settings.members.iter();
        members
            .map(|member| Person::Member(member.harvest_user_id))
            .chain([Person::Own])
            .filter(|who| {
                arrived.outdated.contains(who)
                    || arrived.joined.contains(who)
                    || self.is_carryover_job_due(*who)
            })
            .collect()
    }

    fn is_carryover_job_due(&self, who: Person) -> bool {
        let jobs = &self.carryover_jobs;
        if jobs.running.contains_key(&who) || jobs.failed.contains(&who) {
            return false;
        }
        let (Some(person), Some(inputs)) = (self.person_pensum(who), self.carryover_inputs(who))
        else {
            return false;
        };
        let this_year = self.now.date().year();
        let mut years = inputs.years_to_compute(this_year).into_iter();
        inputs.outdated_from(this_year).is_some()
            || years.any(|year| !person.carryover.contains_key(&(year + 1)))
    }

    /// Starts the jobs of the members after team lead mode was switched on: while it is off, nothing
    /// is calculated for them.
    pub(super) fn follow_team_lead_mode(&mut self) -> Task<Message> {
        if !self.settings.team_lead_mode || self.harvest_user_id.is_none() {
            return Task::none();
        }
        self.start_carryover_jobs_of(|who| *who != Person::Own)
    }

    /// Starts the jobs of all who use the vacation tasks of the user: the user and the members
    /// without own ones.
    pub(super) fn start_jobs_with_own_tasks(&mut self) -> Task<Message> {
        let members = self.team_settings.members.iter();
        let with_other_tasks: Vec<_> = members
            .filter(|member| !member.holiday_task_ids.is_empty())
            .map(|member| Person::Member(member.harvest_user_id))
            .collect();
        self.start_carryover_jobs_of(|who| !with_other_tasks.contains(who))
    }

    fn start_carryover_jobs_of(&mut self, is_wanted: impl Fn(&Person) -> bool) -> Task<Message> {
        let mut people = vec![Person::Own];
        if self.settings.team_lead_mode {
            let members = self.team_settings.members.iter();
            people.extend(members.map(|m| Person::Member(m.harvest_user_id)));
        }
        people.retain(is_wanted);
        let jobs = people.into_iter().map(|who| self.start_carryover_job(who));
        Task::batch(jobs.collect::<Vec<_>>())
    }

    /// Calculates the past years of `who` that are missing, outdated or may have changed, in one
    /// task. It replaces a job of `who` that still runs.
    pub(super) fn start_carryover_job(&mut self, who: Person) -> Task<Message> {
        self.say_closed_lines_again();
        self.run_carryover_job(who, Repeat::Once)
    }

    fn run_carryover_job(&mut self, who: Person, repeat: Repeat) -> Task<Message> {
        self.carryover_jobs.stop(who);
        self.drop_outdated_follow_up(who);
        // While bookings are corrected a job would read half of them; the end of the correction
        // starts one.
        let is_own = who == Person::Own;
        let is_too_early = is_own && self.is_correcting_bookings();
        if is_too_early || !self.can_change_carryover() {
            return Task::none();
        }
        self.take_over_files_of(who);
        let today = self.now.date();
        let corrected_since = self.pensum.corrected_since.filter(|_| is_own);
        let saved = self.change_history_with_files(|history, files| {
            stale_years_of(history, who, corrected_since);
            remove_before_start(history, who, files);
        });
        if self.warn_history_not_saved(saved).is_none() {
            return Task::none();
        }
        let Some(inputs) = self.years_to_calculate(who) else {
            return Task::none();
        };
        let is_correction = self.outdated_from(who).is_some();
        let Some(user_id) = inputs.first().map(|(first, _)| first.user_id) else {
            self.settle_carryover(who);
            return Task::none();
        };
        let (client, user_id) = match self.own_requests(user_id) {
            Ok(request) => request,
            Err(profile_first) => return profile_first,
        };
        let turn = match who {
            Person::Own => None,
            Person::Member(_) => Some(Arc::clone(&self.carryover_jobs.team_turn)),
        };
        let jobs = &mut self.carryover_jobs;
        jobs.last_number += 1;
        let number = jobs.last_number;
        let (task, requests) = Task::perform(
            async move {
                let _turn = match turn {
                    Some(turn) => Some(turn.acquire_owned().await.map_err(|e| super::report(&e))?),
                    None => None,
                };
                let computed = compute_years(&client, user_id, inputs, today).await;
                computed.map_err(|e| {
                    // The log gets the causes too.
                    super::report(&e.source);
                    e.to_string()
                })
            },
            move |result| Message::CarryoverComputed(who, number, result),
        )
        .abortable();
        let job = Job {
            number,
            repeat,
            is_correction,
            _requests: requests.abort_on_drop(),
        };
        jobs.running.insert(who, job);
        task
    }

    /// The past years of `who` to calculate, each with what it is calculated from.
    pub(super) fn years_to_calculate(
        &self,
        who: Person,
    ) -> Option<Vec<(YearInputs, CalculatedWith)>> {
        let inputs = self.carryover_inputs(who)?;
        let years = inputs.years_to_compute(self.now.date().year()).into_iter();
        let of_years = years.filter_map(|year| {
            let (mut from, noted) = (self.year_inputs(who, year)?, inputs.of_year(year));
            from.adjustments = noted.adjustments.unwrap_or(from.adjustments);
            Some((from, noted))
        });
        Some(of_years.collect())
    }

    /// Stores the answer of a job. After an error nothing is stored.
    pub(super) fn on_carryover_computed(
        &mut self,
        who: Person,
        number: u64,
        result: Result<BTreeMap<i32, ComputedCarryover>, String>,
    ) -> Task<Message> {
        let Some(job) = self.carryover_jobs.finish(who, number) else {
            return Task::none();
        };
        match result {
            Ok(years) => self.store_carryovers(who, years, job.repeat),
            Err(cause) => {
                self.carryover_failed(who, &cause);
                Task::none()
            }
        }
    }

    /// Replaces the calculated `years` together, in the history and its copy, and shows the
    /// new figures. Those of a member who was removed meanwhile are dropped.
    fn store_carryovers(
        &mut self,
        who: Person,
        years: BTreeMap<i32, ComputedCarryover>,
        repeat: Repeat,
    ) -> Task<Message> {
        if !self.is_still_in_team(who) {
            return Task::none();
        }
        let before = self.computed_carryover(who);
        let calculated = years.keys().copied().collect();
        let saved = self.change_history(|history| {
            if let Some(person) = entry_mut(history, who) {
                person.carryover.extend(years);
            }
        });
        match saved {
            Ok(()) => {
                self.settle_carryover(who);
                if who == Person::Own {
                    self.pensum.corrected_since = None;
                    self.forget_counted(&calculated);
                }
            }
            Err(HistorySaveError::Store(e)) => {
                let cause = super::report(&e);
                self.carryover_failed(who, &format!("The carryover could not be saved ({cause})"));
                return Task::none();
            }
            // The way out of an unusable history starts the jobs again.
            Err(HistorySaveError::Unusable(_)) => {
                self.warn_history_not_saved(saved);
                return Task::none();
            }
        }
        // Saved without a change too: that reads what another computer typed or set meanwhile.
        self.take_over_files_of(who);
        self.mark_old_fields_unsaved(Person::Own);
        self.mark_old_fields_unsaved(who);
        self.copy_pensum_to_old_fields();
        self.recompute_vacation_summary();
        // Something else may apply by now.
        let again = if repeat == Repeat::Once && self.outdated_from(who).is_some() {
            self.run_carryover_job(who, Repeat::Never)
        } else {
            Task::none()
        };
        let shown = if is_same_carryover(&before, &self.computed_carryover(who)) {
            Task::none()
        } else {
            self.reload_shown_balance(who)
        };
        Task::batch([again, shown])
    }

    fn computed_carryover(&self, who: Person) -> BTreeMap<i32, ComputedCarryover> {
        self.person_pensum(who)
            .map_or_default(|person| person.carryover.clone())
    }

    /// [`Self::reload_shown_balance`] of everyone for whom other figures `arrived`, and of who
    /// joined the team.
    pub(super) fn reload_changed_balances(&mut self, arrived: &Arrived) -> Task<Message> {
        if self.harvest_user_id.is_none() {
            return Task::none();
        }
        // Someone who is not in the team has no card.
        let is_known = |who| old_carryover(who, &self.settings, &self.team_settings).is_some();
        let mut people = arrived.changed.clone();
        let joined = arrived.joined.iter();
        people.extend(joined.filter(|who| !arrived.changed.contains(who)));
        people.retain(|&who| is_known(who));
        let loads = people.into_iter().map(|who| self.reload_shown_balance(who));
        Task::batch(loads.collect::<Vec<_>>())
    }

    /// Loads the balance of `who` again where it is on screen; the other pages load when they are
    /// opened.
    fn reload_shown_balance(&mut self, who: Person) -> Task<Message> {
        match (&self.page, who) {
            (Page::Stats, _) if self.shown_person() == who => self.on_stats_refresh(),
            (Page::Team, Person::Member(id)) => self.load_team_member_stats(id),
            _ => Task::none(),
        }
    }
}

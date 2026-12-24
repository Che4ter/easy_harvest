//! The carryover from year to year, for the user and the team members: one job per person reads
//! all years it needs in one task, and its answer replaces them together. Results are kept in the
//! pensum history; the settings and the team get a copy.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use tokio::sync::Semaphore;

use super::pensum::{
    AdjustmentsFile, Arrived, Basis, HistorySaveError, JustRead, OtherFiles, entry_mut, is_same,
    mark_everything, mark_from, mark_other_input, mark_outdated, mark_superseded, mark_years_of,
    old_carryover, typed_years, typed_years_of,
};
use super::person::YearInputs;
use super::startup::{append_banner_once, remove_banner_lines, replace_banner_line};
use super::tasks::load_year;
use super::{EasyHarvest, HarvestClient, ListEntry, Message, Page, Person, Task};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::{
    CalculatedWith, ComputedCarryover, PensumHistory, PersonPensum,
};
use easy_harvest_core::time::{Date, Timestamp};
use easy_harvest_harvest::client::HarvestError;
use easy_harvest_store::{NotTakenOver, Tracked};

mod new_day;
#[cfg(test)]
pub(super) mod tests;

/// How the banner for the user ends, after the cause.
const OWN_CARRYOVER_FAILED: &str = ", so your balance is not complete. The app tries again later.";

fn is_own_failure(line: &str) -> bool {
    line.ends_with(OWN_CARRYOVER_FAILED)
}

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
    basis: Basis,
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

/// The past years to calculate, in order; the result of a year is carried into the next one. Left
/// out is every year whose result the user typed. A year is calculated when its result
///
/// - is missing, if the person had started by then,
/// - is marked to be calculated again, or
/// - belongs to last year, so that late bookings count; not when it was taken over from an older
///   version.
fn years_to_compute(
    person: &PersonPensum,
    typed: &BTreeSet<i32>,
    first_work_day: Option<Date>,
    current_year: i32,
) -> Vec<i32> {
    let first = first_work_day.map(Date::year);
    let first_known = person.carryover.keys().next().map(|into| into - 1);
    let Some(start) = first.or(first_known) else {
        return Vec::new();
    };
    let is_marked = |year| person.recalculate_from.is_some_and(|mark| mark <= year);
    (start..current_year)
        .filter(|year| !typed.contains(&(year + 1)))
        .filter(|&year| match person.carryover.get(&(year + 1)) {
            None => first.is_some(),
            Some(result) => is_marked(year) || (year + 1 == current_year && !result.adopted),
        })
        .collect()
}

/// Marks the years of `who` that were calculated with something else than what `files` hold now.
pub(super) fn mark_before_job(
    history: &mut PensumHistory,
    who: Person,
    files: &OtherFiles,
    just_read: JustRead,
    current_year: i32,
) {
    mark_outdated(history, who, &files.settings, &files.team);
    mark_other_input(history, who, files, just_read, current_year);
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
        let is_marked = self.person_pensum(who)?.recalculate_from.is_some();
        (is_marked && !self.carryover_jobs.running.contains_key(&who))
            .then_some("Carryover is not up to date")
    }

    /// Notes and says that the years of `who` could not be calculated or saved; nothing was stored,
    /// so the next day and the next start try again.
    fn carryover_failed(&mut self, who: Person, cause: &str) {
        self.carryover_jobs.failed.insert(who);
        let banner = &mut self.error_banner;
        match who {
            Person::Own => {
                let line = format!("{cause}{OWN_CARRYOVER_FAILED}");
                replace_banner_line(banner, is_own_failure, &line);
            }
            Person::Member(_) => append_banner_once(banner, TEAM_CARRYOVER_FAILED),
        }
        self.hide_closed_lines();
    }

    /// Forgets the last failure of `who` with its line in the banner. The one line of the team
    /// stays while another member still has a failure.
    pub(super) fn settle_carryover(&mut self, who: Person) {
        let failed = &mut self.carryover_jobs.failed;
        failed.remove(&who);
        match who {
            Person::Own => {
                remove_banner_lines(&mut self.error_banner, is_own_failure);
                self.forget_closed_lines(is_own_failure);
            }
            Person::Member(_) if failed.iter().all(|who| *who == Person::Own) => {
                let is_theirs = |line: &str| line == TEAM_CARRYOVER_FAILED;
                remove_banner_lines(&mut self.error_banner, is_theirs);
                self.forget_closed_lines(is_theirs);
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
        if !self.mark_carryovers(|h, files| mark_everything(h, who, &files.settings, &files.team)) {
            return Task::none();
        }
        if who == Person::Own {
            self.forget_not_counted();
        }
        self.start_carryover_job(who)
    }

    /// Before an adjustment of `who` in `year` is changed: marks a past year. Returns `false` when
    /// that could not be saved, and the banner says why.
    pub(super) fn mark_adjusted_year(&mut self, who: Person, year: i32) -> bool {
        year >= self.now.date().year()
            || self.change_history_or_warn(|history| mark_years_of(history, who, Some(year)))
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
    /// is no file, which looks as if it were still being synced: after a week it never was there.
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
            Err(NoAdjustments::Missing) if days >= DAYS_FOR_ADJUSTMENTS => {
                AdjustmentsFile::NeverThere
            }
            Err(NoAdjustments::Missing | NoAdjustments::Unusable) => AdjustmentsFile::Unknown,
        }
    }

    /// Takes over what the years of `who` are calculated from, so that a job counts what another
    /// computer changed.
    fn take_over_files_of(&mut self, who: Person) -> JustRead {
        let is_own = who == Person::Own;
        JustRead {
            // The full-time week of the members is there too.
            settings: self.take_over_settings(),
            team: !is_own && self.take_over_team(),
            adjustments: if is_own {
                self.take_over_own_adjustments()
            } else {
                AdjustmentsFile::Unknown
            },
        }
    }

    /// Removes the carryover into `year`, typed or computed, and calculates it and the years
    /// after it again.
    pub(super) fn on_carryover_delete(&mut self, who: Person, year: i32) -> Task<Message> {
        let is_removed = self.change_history_or_warn(|history| {
            if let Some(person) = entry_mut(history, who) {
                person.carryover.remove(&year);
                if let Some(typed) = person.typed_vacation.get_mut(&year) {
                    typed.overtime_hours = None;
                }
                mark_from(person, Some(year));
            }
        });
        self.close_delete_question(who, ListEntry::Carryover(year));
        if !is_removed {
            return Task::none();
        }
        let old = match who {
            Person::Own => Some(&mut self.settings.carryover),
            Person::Member(id) => self
                .team_settings
                .member_mut(id)
                .map(|member| &mut member.carryover),
        };
        if let Some(old) = old {
            old.remove(&year);
        }
        self.mark_old_fields_unsaved(who);
        let is_saved = self.copy_pensum_to_old_fields();
        let days = self.person_pensum(who).map(|p| &p.typed_vacation);
        let has_days = days.is_some_and(|days| days.contains_key(&year));
        let old = old_carryover(who, &self.settings, &self.team_settings);
        let is_typed = old.is_some_and(|(_, old)| typed_years(old).contains(&year));
        // An entry needs its days: one that is still in the file at the next start, and one that
        // another computer has just typed, which the save took over.
        if is_saved && has_days && !is_typed {
            self.change_history_or_warn(|history| {
                if let Some(person) = entry_mut(history, who) {
                    person.typed_vacation.remove(&year);
                }
            });
        }
        self.recompute_vacation_summary();
        self.start_carryover_job(who)
    }

    /// Sets a member's first work day and calculates their carryovers again when it is another
    /// one.
    pub(super) fn set_member_first_work_day(
        &mut self,
        id: i64,
        date: Option<Date>,
    ) -> Task<Message> {
        let who = Person::Member(id);
        let Some(member) = self.team_settings.member_mut(id) else {
            return Task::none();
        };
        let before = std::mem::replace(&mut member.first_work_day, date);
        if before != date && !self.mark_when_outdated(who) {
            if let Some(member) = self.team_settings.member_mut(id) {
                member.first_work_day = before;
            }
            return Task::none();
        }
        self.mark_old_fields_unsaved(who);
        self.copy_pensum_to_old_fields();
        self.team.first_work_day_inputs.remove(&id);
        self.start_carryover_job(who)
    }

    /// Marks the carryovers of `who` when they were calculated with other settings than the ones
    /// in memory. Returns `false` when that could not be saved.
    fn mark_when_outdated(&mut self, who: Person) -> bool {
        self.mark_carryovers(|h, files| mark_outdated(h, who, &files.settings, &files.team))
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

    /// Those who have a mark or miss a year, unless their job runs already or the last one failed
    /// today; after a mark or a member that `arrived` in any case.
    fn due_carryover_jobs(&self, arrived: &Arrived) -> Vec<Person> {
        let members = self.team_settings.members.iter();
        members
            .map(|member| Person::Member(member.harvest_user_id))
            .chain([Person::Own])
            .filter(|who| {
                arrived.marked.contains(who)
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
        let (Some(person), Some((current, old))) = (
            self.person_pensum(who),
            old_carryover(who, &self.settings, &self.team_settings),
        ) else {
            return false;
        };
        let start = current.first_work_day;
        let typed = typed_years_of(person, start, old);
        let years = years_to_compute(person, &typed, start, self.now.date().year());
        person.recalculate_from.is_some()
            || years
                .iter()
                .any(|year| !person.carryover.contains_key(&(year + 1)))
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

    /// Calculates the past years of `who` that are missing, marked or may have changed, in one
    /// task. It replaces a job of `who` that still runs.
    pub(super) fn start_carryover_job(&mut self, who: Person) -> Task<Message> {
        self.say_closed_lines_again();
        self.run_carryover_job(who, Repeat::Once)
    }

    fn run_carryover_job(&mut self, who: Person, repeat: Repeat) -> Task<Message> {
        self.carryover_jobs.stop(who);
        self.drop_outdated_follow_up(who);
        // While bookings are corrected a job would read half of them and remove the mark; the end
        // of the correction starts one.
        let is_own = who == Person::Own;
        let is_too_early = is_own && self.is_correcting_bookings();
        if is_too_early || !self.can_change_carryover() {
            return Task::none();
        }
        let just_read = self.take_over_files_of(who);
        let today = self.now.date();
        let corrected_since = self.pensum.corrected_since.take_if(|_| is_own);
        let is_marked = self.mark_carryovers(|h, files| {
            mark_years_of(h, who, corrected_since);
            mark_before_job(h, who, files, just_read, today.year());
        });
        if !is_marked {
            return Task::none();
        }
        let Some((inputs, basis)) = self.years_to_calculate(who) else {
            return Task::none();
        };
        let is_correction = self
            .person_pensum(who)
            .is_some_and(|person| person.recalculate_from.is_some());
        let Some(user_id) = inputs.first().map(|(first, _)| first.user_id) else {
            // A mark without a year to calculate is settled at once.
            return if is_correction {
                self.store_carryovers(who, BTreeMap::new(), &basis, repeat)
            } else {
                self.settle_carryover(who);
                Task::none()
            };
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
            basis,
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
    ) -> Option<(Vec<(YearInputs, CalculatedWith)>, Basis)> {
        let person = self.person_pensum(who)?;
        let (computed_for, old) = old_carryover(who, &self.settings, &self.team_settings)?;
        let basis = Basis::new(person, who, &self.other_files())?;
        let start = computed_for.first_work_day;
        let typed = typed_years_of(person, start, old);
        let years = years_to_compute(person, &typed, start, self.now.date().year());
        let inputs = years
            .into_iter()
            .filter_map(|year| Some((self.year_inputs(who, year)?, basis.of_year(year))))
            .collect();
        Some((inputs, basis))
    }

    /// Stores the answer of a job. After an error nothing is stored and a mark stays.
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
            Ok(years) => self.store_carryovers(who, years, &job.basis, job.repeat),
            Err(cause) => {
                self.carryover_failed(who, &cause);
                Task::none()
            }
        }
    }

    /// Replaces the calculated `years` together, in the history and its copy, clears the mark and
    /// shows the new figures. Those of a member who was removed meanwhile are dropped.
    fn store_carryovers(
        &mut self,
        who: Person,
        years: BTreeMap<i32, ComputedCarryover>,
        basis: &Basis,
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
                person.recalculate_from = None;
                let is_noted = !person.carryover.is_empty();
                person.computed_for = is_noted.then_some(basis.computed_for);
            }
        });
        match saved {
            Ok(()) => {
                self.settle_carryover(who);
                if who == Person::Own {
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
        let again = if self.mark_when_superseded(who, basis) && repeat == Repeat::Once {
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

    /// After a save: marks the years of `who` again when another computer changed what they are
    /// calculated from while the job ran. Returns whether a mark stands.
    fn mark_when_superseded(&mut self, who: Person, basis: &Basis) -> bool {
        let year = self.now.date().year();
        let is_checked = self.mark_carryovers(|h, files| {
            mark_superseded(h, who, basis, files, year);
        });
        is_checked
            && self
                .person_pensum(who)
                .is_some_and(|person| person.recalculate_from.is_some())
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
            (Page::Team, Person::Member(id)) => self.load_member_card(id),
            _ => Task::none(),
        }
    }
}

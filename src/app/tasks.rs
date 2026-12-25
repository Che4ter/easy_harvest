use super::account::{AccountRequest, Wait};
use super::person::{Person, YearInputs};
use super::project_tracking::EntriesKnown;
use super::{
    BillableMsg, BillableSummary, CurrentUserInfo, EasyHarvest, EntryMsg, HarvestClient, Message,
    ProjectCache, StatsMsg, Task, TeamMsg, VacationMsg, WorkDayStore, YearBalance, YearError,
};
use easy_harvest_core::budget_split::compute_person_split;
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::pensum::WorkHours;
use easy_harvest_core::state::cache::CacheOwner;
use easy_harvest_core::state::project_budgets::BudgetScope;
use easy_harvest_core::stats::{HolidayStats, YearBalanceInput, year_to_date_balance};
use easy_harvest_core::time::Date;
use easy_harvest_harvest::client::HarvestError;
use easy_harvest_update::installer::UpdateError;

// ── Tasks ─────────────────────────────────────────────────────────────────────

/// The app's version, passed to the update crate, which reads no `env!`.
pub(super) const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Derived from `repository` in Cargo.toml.
pub(super) const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// Downloads the update binary at `url`, at most `size` bytes, as this app's version.
pub(super) async fn download_update(url: &str, size: Option<u64>) -> Result<Vec<u8>, UpdateError> {
    easy_harvest_update::installer::download_bytes(url, size, APP_VERSION).await
}

/// Runs blocking work (file I/O) on tokio's blocking pool, so no runtime
/// worker waits on the disk (RSUI-09).
pub(super) async fn on_blocking_pool<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, tokio::task::JoinError> {
    tokio::task::spawn_blocking(work).await
}

/// Reads the project cache off the runtime. A failed read and a failed join
/// both count as no cache: the assignments are then fetched from Harvest.
pub(super) async fn load_project_cache(data_dir: std::path::PathBuf) -> Option<ProjectCache> {
    on_blocking_pool(move || easy_harvest_store::cache::load_projects(&data_dir))
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read the project cache");
            None
        })
}

/// Writes the project cache off the runtime. Best effort: a failure only
/// costs a reload next time, so it is logged and dropped.
pub(super) async fn save_project_cache(cache: ProjectCache, data_dir: std::path::PathBuf) {
    match on_blocking_pool(move || easy_harvest_store::cache::save_projects(&cache, &data_dir))
        .await
    {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::warn!(error = %e, "could not save the project cache"),
        Err(e) => tracing::warn!(error = %e, "could not save the project cache"),
    }
}

impl EasyHarvest {
    /// Fetch the current user's Harvest ID and store it in `harvest_user_id`.
    /// This must be resolved before any time-entry listing task so that
    /// manager-role accounts do not receive other users' entries.
    pub(super) fn load_current_user(&mut self, wait: Wait) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        self.for_account(
            AccountRequest::User,
            wait,
            async move {
                client
                    .get_current_user()
                    .await
                    .map(|u| CurrentUserInfo {
                        id: u.id,
                        is_admin: u.is_administrator(),
                        name: super::connect::full_name(&u),
                    })
                    .map_err(|e| super::report(&e))
            },
            Message::CurrentUserLoaded,
        )
    }

    /// The client and user id a time-entry request needs. Without a known user the message that
    /// loads the profile comes back instead: Harvest answers a request without a user id with
    /// everybody's entries. The profile's arrival loads the open page and the carryover again.
    pub(super) fn own_requests(
        &self,
        user_id: Option<i64>,
    ) -> Result<(HarvestClient, i64), Task<Message>> {
        match (self.client.clone(), user_id) {
            (Some(client), Some(user_id)) => Ok((client, user_id)),
            (Some(_), None) => Err(Task::done(Message::LoadProfile)),
            (None, _) => Err(Task::none()),
        }
    }

    /// Loads the entries of the shown day.
    pub(super) fn load_day(&mut self, wait: Wait) -> Task<Message> {
        // It is looked for again after the answer.
        self.account_requests
            .reads
            .stop(AccountRequest::RunningTimer);
        let date = self.current_date.iso();
        let task = self.for_user(
            AccountRequest::Day,
            wait,
            move |client, user_id| async move {
                client
                    .list_all_time_entries(user_id, &date, &date)
                    .await
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Entry(Box::new(EntryMsg::Loaded(result))),
        );
        if self.is_running(AccountRequest::Day) {
            self.account_requests.day_asked_at = Some(self.now_stamp);
        }
        task
    }

    /// The request replaces the one that runs, so after a refresh by hand it may not take the
    /// cache either.
    pub(super) fn load_assignments_task(&mut self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let force = self.account_requests.is_refresh_awaited;
        let data_dir = self.settings.data_dir.clone();
        let now = self.now_stamp;
        // The account of the client: the one in the settings may come from another computer.
        // During the setup there is no cache: nothing is written into the data folder.
        let user_id = self.harvest_user_id.filter(|_| !self.is_setup_open());
        let owner = user_id.map(|user_id| CacheOwner {
            account_id: client.account_id().to_owned(),
            user_id,
        });
        self.for_account(
            AccountRequest::Assignments,
            Wait::Quiet,
            super::assignments::from_cache_or_api(client, data_dir, owner, now, force),
            |result| Message::Entry(Box::new(EntryMsg::AssignmentsLoaded(result))),
        )
    }

    /// Loads the bookings of the year of `inputs` and hands them to `calculate`, with what the year
    /// is calculated from.
    fn load_year_of<T: Send + 'static>(
        &mut self,
        kind: AccountRequest,
        inputs: Option<YearInputs>,
        calculate: impl FnOnce(&[TimeEntry], &YearInputs) -> T + Send + 'static,
        to_message: impl FnOnce(Result<T, YearError>) -> Message + Send + 'static,
    ) -> Task<Message> {
        let Some(inputs) = inputs else {
            let Some(notice) = self.history_notice() else {
                // A member who is gone is not shown any more.
                self.account_requests.reads.stop(kind);
                return Task::none();
            };
            let missing = std::future::ready(Err(YearError::NoHistory(notice)));
            return self.for_account(kind, Wait::Shown, missing, to_message);
        };
        self.for_user(
            kind,
            Wait::Shown,
            move |client, user_id| async move {
                load_bookings(&client, user_id, inputs.year)
                    .await
                    .map(|entries| calculate(&entries, &inputs))
                    .map_err(|e| YearError::Load(super::report(&e)))
            },
            to_message,
        )
    }

    /// Loads the shown year of the Overtime page.
    pub(super) fn load_stats(&mut self) -> Task<Message> {
        let year = self.overtime_year;
        let balance_end = balance_end_for_year(year, self.now.date());
        self.load_year_of(
            AccountRequest::Overtime,
            self.year_inputs(self.shown_person(), year),
            move |entries, inputs| {
                let balance = year_balance(entries, year, balance_end, inputs);
                let months = month_summaries_ytd(
                    entries,
                    year,
                    inputs.first_work_day,
                    &inputs.hours,
                    &swiss_public_holidays(year),
                    balance_end,
                );
                (balance, months)
            },
            |result| Message::Stats(StatsMsg::Loaded(result)),
        )
    }

    /// Loads the current year of a team member, for their card on the team page.
    pub(super) fn load_team_member_stats(&mut self, id: i64) -> Task<Message> {
        let today = self.now.date();
        self.load_year_of(
            AccountRequest::Member(id),
            self.year_inputs(Person::Member(id), today.year()),
            move |entries, inputs| calculate_year(entries, inputs, today),
            move |result| {
                let result = result.map_err(|e| e.to_string());
                Message::Team(TeamMsg::MemberStatsLoaded(id, result))
            },
        )
    }

    /// Detect a new team member's `first_work_day` from their earliest booked
    /// time entry, so newly added members don't start out accruing negative
    /// overtime for days before they actually started. `Ok(None)` (no entries
    /// yet) is expected for a brand-new hire and is not an error.
    pub(super) fn detect_member_first_work_day(&mut self, id: i64) -> Task<Message> {
        let today = self.now.date().iso();
        self.for_user(
            AccountRequest::FirstWorkDay(id),
            Wait::Quiet,
            move |client, user_id| async move {
                let entries = client
                    .list_all_time_entries(user_id, "2000-01-01", &today)
                    .await
                    .map_err(|e| super::report(&e))?;
                Ok(entries
                    .iter()
                    .filter_map(|e| Date::parse_iso(&e.spent_date))
                    .min())
            },
            move |result: Result<Option<Date>, String>| {
                Message::Team(TeamMsg::FirstWorkDayDetected(id, result))
            },
        )
    }

    /// Loads the entries of the shown year of the Vacation page.
    pub(super) fn load_vacation(&mut self, wait: Wait) -> Task<Message> {
        let year = self.vacation.year;
        self.for_user(
            AccountRequest::Vacation,
            wait,
            move |client, user_id| async move {
                load_bookings(&client, user_id, year)
                    .await
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Vacation(VacationMsg::EntriesLoaded(result)),
        )
    }

    /// Loads the entries of the shown year and month of the Billable page.
    pub(super) fn load_billable(&mut self) -> Task<Message> {
        let year = self.billable.year;
        let (from, to) = match self.billable.month {
            None => year_range(year),
            Some(m) => {
                // An impossible month or year has no range to load.
                let (Some(first), Some(last)) =
                    (Date::month_start(year, m), Date::month_end(year, m))
                else {
                    return Task::none();
                };
                (first.iso(), last.iso())
            }
        };
        self.for_user(
            AccountRequest::Billable,
            Wait::Shown,
            move |client, user_id| async move {
                client
                    .list_all_time_entries(user_id, &from, &to)
                    .await
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Billable(BillableMsg::EntriesLoaded(result)),
        )
    }

    /// Reload the work day store if `current_date` has crossed into a new month.
    pub(super) fn maybe_reload_work_day_store(&mut self) {
        let y = self.current_date.year();
        let m = self.current_date.month();
        if self.work_day_store.year != y || self.work_day_store.month != m {
            let (store, problem) = WorkDayStore::load(&self.settings.data_dir, y, m);
            self.work_day_store = store;
            self.notices.add_problems(problem);
        }
    }

    /// Update the tray's phase so the context menu shows the correct actions.
    pub(super) fn sync_tray_phase(&self) {
        let Some(tray) = &self.tray else {
            return;
        };
        if self.is_setup_open() {
            tray.show(None);
            return;
        }
        let today = self.now.date();
        // work_day_store is scoped to whatever month the Day view's
        // current_date is showing, which may not be today's month (e.g.
        // the user browsed to a different month). Load today's month
        // directly in that case so the tray reflects the actual
        // in-progress work day instead of falling back to "Not started".
        let day = if self.work_day_store.year == today.year()
            && self.work_day_store.month == today.month()
        {
            self.work_day_store.get_or_default(today)
        } else {
            WorkDayStore::load(&self.settings.data_dir, today.year(), today.month())
                .0
                .get_or_default(today)
        };
        tray.show(Some(day.phase()));
    }

    pub(super) fn recompute_billable_summary(&mut self) {
        use std::collections::HashMap;
        let entries = &self.billable.entries;
        // The sum of nothing would be -0, which reads "-0.0".
        let total = |sum, e: &easy_harvest_core::models::TimeEntry| sum + e.hours;
        let total_hours = entries.iter().fold(0.0, total);
        let billable_hours = entries.iter().filter(|e| e.billable).fold(0.0, total);
        let non_billable_hours = total_hours - billable_hours;
        let billable_pct = if total_hours > 0.0 {
            billable_hours / total_hours
        } else {
            0.0
        };

        // Group by project
        let mut map: HashMap<i64, (&str, &str, f64, f64)> = HashMap::new();
        for e in entries {
            let rec =
                map.entry(e.project.id)
                    .or_insert((&e.project.name, &e.client.name, 0.0, 0.0));
            rec.3 += e.hours;
            if e.billable {
                rec.2 += e.hours;
            }
        }
        let mut projects: Vec<(String, String, f64, f64)> = map
            .into_values()
            .map(|(name, client, b, t)| (name.to_owned(), client.to_owned(), b, t))
            .collect();
        projects.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

        self.billable.summary = Some(BillableSummary {
            billable_hours,
            non_billable_hours,
            billable_pct,
            projects,
        });
    }

    pub(super) fn recompute_project_options(&mut self) {
        self.cached_project_options = self.favorites.sorted_options(&self.assignments);
    }

    /// The day target of the shown date for the shown person.
    pub(super) fn recompute_expected_hours(&mut self) {
        let date = self.current_date;
        self.cached_expected_hours = self
            .work_hours(self.shown_person())
            .target(date, &swiss_public_holidays(date.year()));
    }

    /// Loads the entries that count for the manual budgets of the shown year. Without a budget there
    /// is nothing to ask for.
    pub(super) fn load_project_entries(&mut self) -> Task<Message> {
        use super::project_tracking::ProjectTrackingMsg;
        if self.project_tracking.entries_known == EntriesKnown::OldTeam {
            self.project_tracking.entries_known = EntriesKnown::Nothing;
        }
        let year = self.project_tracking.year;
        if self.project_tracking.budgets.budgets_for(year).is_empty() {
            self.account_requests.reads.stop(AccountRequest::Projects);
            return Task::none();
        }

        let (from, end) = year_range(year);
        let today = self.now.date();
        // Another year in full: bookings planned for next year count against its budgets.
        let to = if year == today.year() {
            today.iso()
        } else {
            end
        };

        // Collect all project IDs from this year's budgets.
        let all_project_ids: std::collections::HashSet<i64> = self
            .project_tracking
            .budgets
            .budgets_for(year)
            .iter()
            .flat_map(|b| b.project_ids.iter().copied())
            .collect();

        let member_ids: Vec<i64> = if self.team_scope_active()
            && self
                .project_tracking
                .budgets
                .budgets_for(year)
                .iter()
                .any(|b| b.scope == BudgetScope::MeAndTeam)
        {
            self.team_settings
                .members
                .iter()
                .map(|m| m.harvest_user_id)
                .filter(|id| Some(*id) != self.harvest_user_id)
                .collect()
        } else {
            Vec::new()
        };
        self.for_user(
            AccountRequest::Projects,
            Wait::Shown,
            move |client, user_id| async move {
                let mut all_entries = client
                    .list_all_time_entries(user_id, &from, &to)
                    .await
                    .map_err(|e| super::report(&e))?;
                for member_id in member_ids {
                    let theirs = client
                        .list_all_time_entries(member_id, &from, &to)
                        .await
                        .map_err(|e| super::report(&e))?;
                    all_entries.extend(theirs);
                }
                let filtered: Vec<_> = dedup_entries_by_id(all_entries)
                    .into_iter()
                    .filter(|e| all_project_ids.contains(&e.project.id))
                    .collect();
                Ok(filtered)
            },
            |result| Message::ProjectTracking(ProjectTrackingMsg::EntriesLoaded(result)),
        )
    }

    /// Fetches the user's project assignments and the budget report. A 403 on
    /// either (no permission for reports) yields `Ok(None)`.
    pub(super) fn load_managed_budgets(&mut self) -> Task<Message> {
        use super::project_tracking::ProjectTrackingMsg;
        // A personal budget counts the user's own hours only, so who that is must be known.
        self.for_user(
            AccountRequest::Budgets,
            Wait::Quiet,
            |client, _| async move {
                let fetched = async {
                    let assignments = client.list_all_my_project_assignments().await?;
                    // Users without manager rights get a 403 on the report; they
                    // still see personal budgets from their own assignments.
                    let reports = match client.list_all_project_budget_reports().await {
                        Err(HarvestError::Api { status: 403 }) => Vec::new(),
                        other => other?,
                    };
                    Ok::<_, HarvestError>((assignments, reports))
                }
                .await;
                match fetched {
                    Ok(data) => Ok(Some(data)),
                    Err(HarvestError::Api { status: 403 }) => Ok(None),
                    Err(e) => Err(super::report(&e)),
                }
            },
            |result| Message::ProjectTracking(ProjectTrackingMsg::ManagedLoaded(result)),
        )
    }

    /// One task per managed budget computing its per-person split; at most
    /// three run their Harvest requests concurrently.
    pub(super) fn load_managed_splits(&mut self) -> Task<Message> {
        use super::project_tracking::ProjectTrackingMsg;
        let today = self.now.date();
        let month_start = today.shift_month(0).unwrap_or(today).iso();
        let permits = std::sync::Arc::new(tokio::sync::Semaphore::new(3));
        let managed = self.project_tracking.managed.clone();
        let splits = managed.into_iter().map(|m| {
            let permits = std::sync::Arc::clone(&permits);
            let project_id = m.project_id;
            let by_task = m.budget_by == "task";
            let from = m.is_monthly.then(|| month_start.clone());
            let spent = m.spent_hours;
            let personal = m.personal;
            self.for_user(
                AccountRequest::Split(project_id),
                Wait::Quiet,
                move |client, user_id| async move {
                    let _permit = permits.acquire().await.map_err(|e| super::report(&e))?;
                    let counted_tasks: Option<std::collections::HashSet<i64>> = if by_task {
                        let tas = client
                            .list_all_project_task_assignments(project_id)
                            .await
                            .map_err(|e| super::report(&e))?;
                        Some(
                            tas.into_iter()
                                .filter(|t| t.budget.is_some())
                                .map(|t| t.task.id)
                                .collect(),
                        )
                    } else {
                        None
                    };
                    let mut entries = client
                        .list_all_project_time_entries(project_id, from.as_deref(), None)
                        .await
                        .map_err(|e| super::report(&e))?;
                    if personal {
                        // Only the user's own hours count against a personal
                        // budget; there is no Harvest total to scale to.
                        entries.retain(|e| e.user.id == user_id);
                        return Ok(compute_person_split(&entries, None, None, Some(user_id), 4));
                    }
                    Ok(compute_person_split(
                        &entries,
                        counted_tasks.as_ref(),
                        Some(spent),
                        Some(user_id),
                        4,
                    ))
                },
                move |result| {
                    Message::ProjectTracking(ProjectTrackingMsg::SplitLoaded(project_id, result))
                },
            )
        });
        Task::batch(splits.collect::<Vec<_>>())
    }

    /// Counts the entries for the manual budgets of the year; without the entries of that year
    /// there is no summary, because nothing booked and nothing known are not the same.
    pub(super) fn recompute_project_tracking_summaries(&mut self) {
        let year = self.project_tracking.year;
        let entries = &self.project_tracking.entries;
        if entries.is_empty() && self.project_tracking.entries_known != EntriesKnown::Year(year) {
            self.project_tracking.summaries.clear();
            return;
        }
        // Me + team falls back to Me when team mode is off or there are no
        // members; the stored scope is left untouched.
        let mut budgets = self.project_tracking.budgets.budgets_for(year).to_vec();
        if !self.team_scope_active() {
            for b in &mut budgets {
                b.scope = BudgetScope::Me;
            }
        }
        self.project_tracking.summaries =
            compute_budget_summaries(&budgets, entries, self.harvest_user_id);
    }

    /// Drops the entries and summaries of the manual budgets, also those on their way: for another
    /// year, before a load, or for another team.
    pub(super) fn invalidate_project_tracking_entries(&mut self) {
        self.account_requests.reads.stop(AccountRequest::Projects);
        self.project_tracking.entries_known = EntriesKnown::Nothing;
        self.project_tracking.entries_failed = None;
        self.project_tracking.entries.clear();
        self.project_tracking.entries.shrink_to_fit();
        self.project_tracking.summaries.clear();
    }

    /// Whether "Me + team" can take effect: team lead mode on and members exist.
    pub(super) fn team_scope_active(&self) -> bool {
        self.settings.team_lead_mode && !self.team_settings.members.is_empty()
    }
}

/// Drops repeated entries (same Harvest entry id), keeping the first occurrence.
pub(super) fn dedup_entries_by_id(
    entries: Vec<easy_harvest_core::models::TimeEntry>,
) -> Vec<easy_harvest_core::models::TimeEntry> {
    let mut seen = std::collections::HashSet::new();
    entries.into_iter().filter(|e| seen.insert(e.id)).collect()
}

// ── Budget summary computation (pure, testable) ────────────────────────────

pub(super) fn compute_budget_summaries(
    budgets: &[easy_harvest_core::state::project_budgets::ProjectBudget],
    entries: &[easy_harvest_core::models::TimeEntry],
    current_user_id: Option<i64>,
) -> Vec<super::project_tracking::BudgetSummary> {
    budgets
        .iter()
        .map(|budget| {
            let counted: Vec<easy_harvest_core::models::TimeEntry> = entries
                .iter()
                .filter(|e| budget.project_ids.contains(&e.project.id))
                .filter(|e| match (budget.scope, current_user_id) {
                    (BudgetScope::Me, Some(uid)) => e.user.id == uid,
                    _ => true,
                })
                .cloned()
                .collect();
            let used_hours: f64 = counted
                .iter()
                // The sum of nothing would be -0, which reads "-0%".
                .fold(0.0, |sum, e| sum + e.hours);
            let split = compute_person_split(&counted, None, None, current_user_id, 4);
            let remaining_hours = budget.budget_hours - used_hours;
            let pct_used = if budget.budget_hours > 0.0 {
                used_hours / budget.budget_hours
            } else {
                0.0
            };
            super::project_tracking::BudgetSummary {
                budget: budget.clone(),
                used_hours,
                remaining_hours,
                pct_used,
                split,
            }
        })
        .collect()
}

/// The last date that counts toward `year`'s balance: today, or 31 December of a past year. A
/// year that has not begun ends before it starts, so it has no expected hours and no balance yet;
/// vacation planned in it still counts in the holiday statistics, which read every entry.
pub(super) fn balance_end_for_year(year: i32, today: Date) -> Date {
    Date::new(year, 12, 31).map_or(today, |last| last.min(today))
}

/// Loads the entries of the year of `inputs` and calculates its balance and vacation.
pub(super) async fn load_year(
    client: &HarvestClient,
    user_id: i64,
    inputs: &YearInputs,
    today: Date,
) -> Result<(YearBalance, HolidayStats), HarvestError> {
    let entries = load_bookings(client, user_id, inputs.year).await?;
    Ok(calculate_year(&entries, inputs, today))
}

/// The first and the last date of `year`, as Harvest takes them.
fn year_range(year: i32) -> (String, String) {
    (format!("{year}-01-01"), format!("{year}-12-31"))
}

/// Everything `user_id` has booked in `year`.
///
/// # Errors
///
/// - A [`HarvestError`] when the bookings do not come.
pub(super) async fn load_bookings(
    client: &HarvestClient,
    user_id: i64,
    year: i32,
) -> Result<Vec<TimeEntry>, HarvestError> {
    let (from, to) = year_range(year);
    client.list_all_time_entries(user_id, &from, &to).await
}

/// [`year_balance_and_holidays`] of the year of `inputs` up to `today`.
pub(super) fn calculate_year(
    entries: &[TimeEntry],
    inputs: &YearInputs,
    today: Date,
) -> (YearBalance, HolidayStats) {
    let balance_end = balance_end_for_year(inputs.year, today);
    year_balance_and_holidays(entries, inputs.year, balance_end, inputs)
}

/// The balance of `year` up to `balance_end`: the one calculation behind the statistics page, the
/// team cards and every carryover.
fn year_balance(
    all_entries: &[TimeEntry],
    year: i32,
    balance_end: Date,
    inputs: &YearInputs,
) -> YearBalance {
    year_to_date_balance(YearBalanceInput {
        entries: &entries_up_to(all_entries, balance_end),
        year,
        effective_start: inputs.first_work_day,
        hours: &inputs.hours,
        public_holidays: &swiss_public_holidays(year),
        carryover_hours: inputs.carried.overtime_hours,
        manual_adjustments_hours: inputs.adjustments,
        as_of: balance_end,
    })
}

/// The entries dated `end` or earlier.
fn entries_up_to(entries: &[TimeEntry], end: Date) -> Vec<TimeEntry> {
    let end = end.iso();
    entries
        .iter()
        .filter(|e| e.spent_date.as_str() <= end.as_str())
        .cloned()
        .collect()
}

/// The balance of `year` up to `balance_end`, and the vacation of the whole year.
pub(super) fn year_balance_and_holidays(
    all_entries: &[easy_harvest_core::models::TimeEntry],
    year: i32,
    balance_end: Date,
    inputs: &YearInputs,
) -> (YearBalance, HolidayStats) {
    let balance = year_balance(all_entries, year, balance_end, inputs);
    let holidays = easy_harvest_core::stats::holiday_stats(
        all_entries,
        year,
        &inputs.holiday_task_ids,
        inputs.total_holiday_days(),
        &inputs.hours,
    );
    (balance, holidays)
}

/// Compute month summaries using only entries up to `balance_end`
/// (YTD-capped view).  The caller may pass the full `all_entries` slice;
/// this function applies the `≤ balance_end` filter internally so that
/// future entries in the current year do not inflate past-month totals.
///
/// Extracted from the `load_stats` closure so it can be unit-tested
/// without an async client.
pub(super) fn month_summaries_ytd(
    all_entries: &[easy_harvest_core::models::TimeEntry],
    year: i32,
    effective_start: Option<Date>,
    hours: &WorkHours,
    public_holidays: &[easy_harvest_core::holidays::PublicHoliday],
    balance_end: Date,
) -> Vec<easy_harvest_core::stats::MonthSummary> {
    easy_harvest_core::stats::month_summaries(
        &entries_up_to(all_entries, balance_end),
        year,
        effective_start,
        hours,
        public_holidays,
        balance_end,
    )
}

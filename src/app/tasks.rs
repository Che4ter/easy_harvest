use super::{
    BillableMsg, BillableSummary, CurrentUserInfo, EasyHarvest, EntryMsg, Message, ProjectCache,
    SettingsMsg, StatsMsg, Task, TeamMsg, VacationMsg, VacationSummary, WorkDayStore,
};
use crate::holidays::swiss_public_holidays;
use crate::state::project_budgets::BudgetScope;
use crate::stats::{YearBalanceInput, year_to_date_balance};
use crate::time::Date;

// ── Tasks ─────────────────────────────────────────────────────────────────────

/// Parse a strict `vMAJOR.MINOR.PATCH` semver tag.
/// Returns `None` for anything with pre-release suffixes (e.g. `v1.6.0-beta.1`)
/// so that pre-release tags never trigger the update banner.
fn parse_semver(v: &str) -> Option<(u32, u32, u32)> {
    let v = v.trim_start_matches('v');
    // Reject anything with a pre-release or build-metadata suffix.
    if v.contains('-') || v.contains('+') {
        return None;
    }
    let mut parts = v.splitn(3, '.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch: u32 = parts.next()?.parse().ok()?; // patch is required
    Some((major, minor, patch))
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
    on_blocking_pool(move || crate::store::cache::load_projects(&data_dir))
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read the project cache");
            None
        })
}

/// Writes the project cache off the runtime. Best effort: a failure only
/// costs a reload next time, so it is logged and dropped.
pub(super) async fn save_project_cache(cache: ProjectCache, data_dir: std::path::PathBuf) {
    match on_blocking_pool(move || crate::store::cache::save_projects(&cache, &data_dir)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::warn!(error = %e, "could not save the project cache"),
        Err(e) => tracing::warn!(error = %e, "could not save the project cache"),
    }
}

/// Book every entry. When one fails, delete the ones already created so no
/// partial booking stays behind. The error is the booking error; when a
/// deletion fails too, it also says that some days remain in Harvest.
pub(super) async fn book_all_or_undo(
    client: &crate::harvest::client::HarvestClient,
    entries: Vec<crate::harvest::models::CreateTimeEntry>,
) -> Result<Vec<crate::harvest::models::TimeEntry>, String> {
    let mut created = Vec::new();
    for entry in entries {
        match client.create_time_entry(&entry).await {
            Ok(e) => created.push(e),
            Err(e) => {
                let mut undone = true;
                for created_entry in &created {
                    if client.delete_time_entry(created_entry.id).await.is_err() {
                        undone = false;
                    }
                }
                let text = super::report(&e);
                return Err(if undone {
                    text
                } else {
                    format!("{text} — some days could not be removed again; check Harvest.")
                });
            }
        }
    }
    Ok(created)
}

impl EasyHarvest {
    /// Check GitHub releases for a newer version. Fires once on startup and
    /// resolves to `Some((tag, assets))` when a newer stable release is available, or
    /// `None` otherwise. Silently swallows all network/parse errors.
    pub(super) fn check_for_update_task() -> Task<Message> {
        // Derived from `repository` in Cargo.toml via CARGO_PKG_REPOSITORY.
        const REPO: &str = env!("CARGO_PKG_REPOSITORY");

        Task::perform(
            async move {
                // Turn "https://github.com/owner/repo" or
                // "https://github.com/owner/repo.git" → "owner/repo"
                let slug = REPO
                    .trim_start_matches("https://github.com/")
                    .trim_end_matches('/')
                    .trim_end_matches(".git");
                if slug.is_empty() || !slug.contains('/') || slug.starts_with('/') {
                    return None;
                }
                let url = format!("https://api.github.com/repos/{slug}/releases/latest");
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(10))
                    .build()
                    .ok()?;
                let resp = client
                    .get(&url)
                    .header(
                        "User-Agent",
                        concat!("easy-harvest/", env!("CARGO_PKG_VERSION")),
                    )
                    .header("Accept", "application/vnd.github+json")
                    .send()
                    .await
                    .ok()?;

                if !resp.status().is_success() {
                    return None;
                }

                let json: serde_json::Value = resp.json().await.ok()?;

                // Skip drafts and pre-releases (belt-and-suspenders on top of
                // what the /releases/latest endpoint already enforces).
                if json
                    .get("draft")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                {
                    return None;
                }
                if json
                    .get("prerelease")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                {
                    return None;
                }

                let tag = json.get("tag_name")?.as_str()?;
                let current = parse_semver(env!("CARGO_PKG_VERSION"))?;
                let latest = parse_semver(tag)?;

                if latest <= current {
                    return None;
                }

                let assets = json
                    .get("assets")
                    .and_then(|v| v.as_array())
                    .and_then(|arr| crate::update_installer::find_update_assets(arr));

                Some((tag.to_owned(), assets))
            },
            Message::UpdateCheckResult,
        )
    }

    /// Fetch the current user's Harvest ID and store it in `harvest_user_id`.
    /// This must be resolved before any time-entry listing task so that
    /// manager-role accounts do not receive other users' entries.
    pub(super) fn load_current_user_task(&self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        Task::perform(
            async move {
                client
                    .get_current_user()
                    .await
                    .map(|u| CurrentUserInfo {
                        id: u.id,
                        is_admin: u.is_admin,
                    })
                    .map_err(|e| super::report(&e))
            },
            Message::CurrentUserLoaded,
        )
    }

    pub(super) fn load_entries_task(&self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let date = self.current_date.iso();
        let r#gen = self.entries_gen;
        let user_id = self.effective_user_id();
        Task::perform(
            async move {
                client
                    .list_all_time_entries(user_id, &date, &date)
                    .await
                    .map_err(|e| super::report(&e))
            },
            move |result| Message::Entry(Box::new(EntryMsg::Loaded(r#gen, result))),
        )
    }

    pub(super) fn load_assignments_task(&self) -> Task<Message> {
        self.load_assignments_task_inner(false)
    }

    pub(super) fn force_load_assignments_task(&self) -> Task<Message> {
        self.load_assignments_task_inner(true)
    }

    fn load_assignments_task_inner(&self, force: bool) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let data_dir = self.settings.data_dir.clone();
        let assignments_gen = self.assignments_gen;
        let now = self.now_stamp;
        Task::perform(
            async move {
                // Try cache first (24-hour TTL), unless the user explicitly requested a sync.
                if !force
                    && let Some(cache) = load_project_cache(data_dir.clone()).await
                    && cache.is_valid(now)
                {
                    return Ok(cache.assignments);
                }
                let assignments = client
                    .list_all_my_project_assignments()
                    .await
                    .map_err(|e| super::report(&e))?;
                save_project_cache(ProjectCache::new(assignments.clone(), now), data_dir).await;
                Ok(assignments)
            },
            // M4-F3: pass the generation counter so stale responses are discarded.
            move |result| {
                Message::Entry(Box::new(EntryMsg::AssignmentsLoaded(
                    assignments_gen,
                    result,
                )))
            },
        )
    }

    pub(super) fn load_stats_task(&self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let today = self.now.date();
        let year = self.overtime_year;
        let from = format!("{year}-01-01");
        let to = format!("{year}-12-31");
        let balance_end = balance_end_for_year(year, today);
        let (
            user_id,
            expected_per_day,
            carryover,
            holiday_task_ids,
            total_holiday_days,
            first_work_day,
            adj_total,
        ) = match self.impersonated_member() {
            Some(member) => (
                Some(member.harvest_user_id),
                member.expected_hours_per_day(self.settings.total_weekly_hours),
                member.overtime_carryover_for(year),
                member.holiday_task_ids.clone(),
                member.effective_holiday_days_for(year, self.settings.total_weekly_hours),
                member.first_work_day,
                member.overtime_adjustments.adjustments_total(year),
            ),
            None => (
                self.harvest_user_id,
                self.settings.expected_hours_per_day(),
                self.settings.overtime_carryover_for(year),
                self.settings.holiday_task_ids.clone(),
                self.settings.effective_holiday_days_for(year),
                self.settings.first_work_day,
                self.overtime_adjustments.adjustments_total(year),
            ),
        };
        let public_holidays = swiss_public_holidays(year);
        let r#gen = self.stats_gen;

        Task::perform(
            async move {
                let all_entries = client
                    .list_all_time_entries(user_id, &from, &to)
                    .await
                    .map_err(|e| super::report(&e))?;

                // Use first_work_day as effective start when it falls in the target year so
                // expected hours are not inflated by months the user wasn't employed yet.
                let effective_start = first_work_day.filter(|d| d.year() == year);
                let (balance, holidays) = year_balance_and_holidays(YearBalanceRequest {
                    all_entries: &all_entries,
                    year,
                    balance_end,
                    effective_start,
                    expected_hours_per_day: expected_per_day,
                    public_holidays: &public_holidays,
                    carryover,
                    adj_total,
                    holiday_task_ids: &holiday_task_ids,
                    total_holiday_days,
                });
                // M1-F4: month summaries must use ytd_entries (≤ balance_end) so
                // future entries in the current year don't inflate past-month
                // balances.  all_entries is used only for holiday stats, which
                // needs the full year to count booked future vacation.
                let months = month_summaries_ytd(
                    &all_entries,
                    year,
                    effective_start,
                    expected_per_day,
                    &public_holidays,
                    balance_end,
                );
                Ok((balance, holidays, months))
            },
            move |result| Message::Stats(StatsMsg::Loaded(r#gen, result)),
        )
    }

    /// Background task: load stats for a specific past `year` to derive carryover into
    /// `year + 1`.  Does NOT affect `self.overtime_year` or any loading state.
    pub(super) fn load_carryover_sync_task(&self, year: i32, r#gen: u64) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let today = self.now.date();
        let from = format!("{year}-01-01");
        let to = format!("{year}-12-31");
        let balance_end = balance_end_for_year(year, today);
        let expected_per_day = self.settings.expected_hours_per_day();
        let public_holidays = swiss_public_holidays(year);
        let carryover = self.settings.overtime_carryover_for(year);
        let holiday_task_ids = self.settings.holiday_task_ids.clone();
        let total_holiday_days = self.settings.effective_holiday_days_for(year);
        let first_work_day = self.settings.first_work_day;
        let adj_total = self.overtime_adjustments.adjustments_total(year);
        let user_id = self.harvest_user_id;

        Task::perform(
            async move {
                let all_entries = client
                    .list_all_time_entries(user_id, &from, &to)
                    .await
                    .map_err(|e| super::report(&e))?;

                let effective_start = first_work_day.filter(|d| d.year() == year);
                let (balance, holidays) = year_balance_and_holidays(YearBalanceRequest {
                    all_entries: &all_entries,
                    year,
                    balance_end,
                    effective_start,
                    expected_hours_per_day: expected_per_day,
                    public_holidays: &public_holidays,
                    carryover,
                    adj_total,
                    holiday_task_ids: &holiday_task_ids,
                    total_holiday_days,
                });
                Ok((balance, holidays))
            },
            move |result| Message::Settings(SettingsMsg::CarryoverSyncLoaded(r#gen, year, result)),
        )
    }

    /// Fetch current-year time entries for one team member and compute their
    /// overtime/vacation stats via the same `year_balance_and_holidays` helper
    /// the personal Stats page uses — the calculation is identical, only the
    /// entries source (this member's Harvest user ID) and config (their
    /// `TeamMember`) differ from the personal-account version.
    pub(super) fn load_team_member_stats_task(
        &self,
        member: &crate::state::team::TeamMember,
    ) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let today = self.now.date();
        let year = today.year();
        let from = format!("{year}-01-01");
        let to = format!("{year}-12-31");
        let balance_end = balance_end_for_year(year, today);
        let expected_per_day = member.expected_hours_per_day(self.settings.total_weekly_hours);
        let public_holidays = swiss_public_holidays(year);
        let carryover = member.overtime_carryover_for(year);
        let holiday_task_ids = member.holiday_task_ids.clone();
        let total_holiday_days =
            member.effective_holiday_days_for(year, self.settings.total_weekly_hours);
        let first_work_day = member.first_work_day;
        let adj_total = member.overtime_adjustments.adjustments_total(year);
        let r#gen = self.team.r#gen;
        let user_id = member.harvest_user_id;

        Task::perform(
            async move {
                let all_entries = client
                    .list_all_time_entries(Some(user_id), &from, &to)
                    .await
                    .map_err(|e| super::report(&e))?;
                let effective_start = first_work_day.filter(|d| d.year() == year);
                Ok(year_balance_and_holidays(YearBalanceRequest {
                    all_entries: &all_entries,
                    year,
                    balance_end,
                    effective_start,
                    expected_hours_per_day: expected_per_day,
                    public_holidays: &public_holidays,
                    carryover,
                    adj_total,
                    holiday_task_ids: &holiday_task_ids,
                    total_holiday_days,
                }))
            },
            move |result| Message::Team(TeamMsg::MemberStatsLoaded(r#gen, user_id, result)),
        )
    }

    /// Background task: load stats for a team member's specific past `year`
    /// to derive their carryover into `year + 1`. Mirrors
    /// `load_carryover_sync_task` exactly, parameterized by `member` instead
    /// of `self.settings`/`self.overtime_adjustments`.
    pub(super) fn load_team_carryover_sync_task(
        &self,
        member: &crate::state::team::TeamMember,
        year: i32,
        r#gen: u64,
    ) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let today = self.now.date();
        let from = format!("{year}-01-01");
        let to = format!("{year}-12-31");
        let balance_end = balance_end_for_year(year, today);
        let expected_per_day = member.expected_hours_per_day(self.settings.total_weekly_hours);
        let public_holidays = swiss_public_holidays(year);
        let carryover = member.overtime_carryover_for(year);
        let holiday_task_ids = member.holiday_task_ids.clone();
        let total_holiday_days =
            member.effective_holiday_days_for(year, self.settings.total_weekly_hours);
        let first_work_day = member.first_work_day;
        let adj_total = member.overtime_adjustments.adjustments_total(year);
        let user_id = member.harvest_user_id;

        Task::perform(
            async move {
                let all_entries = client
                    .list_all_time_entries(Some(user_id), &from, &to)
                    .await
                    .map_err(|e| super::report(&e))?;
                let effective_start = first_work_day.filter(|d| d.year() == year);
                Ok(year_balance_and_holidays(YearBalanceRequest {
                    all_entries: &all_entries,
                    year,
                    balance_end,
                    effective_start,
                    expected_hours_per_day: expected_per_day,
                    public_holidays: &public_holidays,
                    carryover,
                    adj_total,
                    holiday_task_ids: &holiday_task_ids,
                    total_holiday_days,
                }))
            },
            move |result| Message::Team(TeamMsg::CarryoverSyncLoaded(user_id, r#gen, year, result)),
        )
    }

    /// Fetch the full company user directory (`GET /v2/users`) for the
    /// roster picker. Administrator-only endpoint — callers must check
    /// `self.harvest_user_is_admin` before dispatching this.
    pub(super) fn load_team_directory_task(&self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        Task::perform(
            async move { client.list_all_users().await.map_err(|e| super::report(&e)) },
            |result| Message::Team(TeamMsg::DirectoryLoaded(result)),
        )
    }

    /// Detect a new team member's `first_work_day` from their earliest booked
    /// time entry, so newly added members don't start out accruing negative
    /// overtime for days before they actually started. `Ok(None)` (no entries
    /// yet) is expected for a brand-new hire and is not an error.
    pub(super) fn detect_member_first_work_day_task(&self, user_id: i64) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let today = self.now.date().iso();
        Task::perform(
            async move {
                let entries = client
                    .list_all_time_entries(Some(user_id), "2000-01-01", &today)
                    .await
                    .map_err(|e| super::report(&e))?;
                Ok(entries
                    .iter()
                    .filter_map(|e| Date::parse_iso(&e.spent_date))
                    .min())
            },
            move |result: Result<Option<Date>, String>| {
                Message::Team(TeamMsg::FirstWorkDayDetected(user_id, result))
            },
        )
    }

    pub(super) fn load_vacation_task(&self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let year = self.vacation.year;
        let from = format!("{year}-01-01");
        let to = format!("{year}-12-31");
        let r#gen = self.vacation_gen;
        let user_id = self.effective_user_id();
        Task::perform(
            async move {
                client
                    .list_all_time_entries(user_id, &from, &to)
                    .await
                    .map_err(|e| super::report(&e))
            },
            move |result| Message::Vacation(VacationMsg::EntriesLoaded(r#gen, result)),
        )
    }

    pub(super) fn load_billable_task(&self) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let year = self.billable.year;
        let (from, to) = match self.billable.month {
            None => (format!("{year}-01-01"), format!("{year}-12-31")),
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
        let r#gen = self.billable_gen;
        let user_id = self.harvest_user_id;
        Task::perform(
            async move {
                client
                    .list_all_time_entries(user_id, &from, &to)
                    .await
                    .map_err(|e| super::report(&e))
            },
            move |result| Message::Billable(BillableMsg::EntriesLoaded(r#gen, result)),
        )
    }

    pub(super) fn submit_vacation_task(
        &self,
        entries: Vec<crate::harvest::models::CreateTimeEntry>,
    ) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        Task::perform(
            async move { book_all_or_undo(&client, entries).await },
            |result| Message::Vacation(VacationMsg::EntriesCreated(result)),
        )
    }

    /// Reload the work day store if `current_date` has crossed into a new month.
    pub(super) fn maybe_reload_work_day_store(&mut self) {
        let y = self.current_date.year();
        let m = self.current_date.month();
        if self.work_day_store.year != y || self.work_day_store.month != m {
            let (store, corrupt) = WorkDayStore::load(&self.settings.data_dir, y, m);
            self.work_day_store = store;
            if let Some(banner) =
                crate::store::io::corrupt_banner(&corrupt.into_iter().collect::<Vec<_>>())
            {
                super::append_banner(&mut self.error_banner, banner);
            }
        }
    }

    /// Update the tray's phase so the context menu shows the correct actions.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn sync_tray_phase(&self) {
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
        if let Ok(mut lock) = self.tray_phase.lock() {
            *lock = day.phase();
        }
        self.tray_update_notify.notify_one();
    }

    pub(super) fn recompute_billable_summary(&mut self) {
        use std::collections::HashMap;
        let entries = &self.billable.entries;
        let total_hours: f64 = entries.iter().map(|e| e.hours).sum();
        let billable_hours: f64 = entries.iter().filter(|e| e.billable).map(|e| e.hours).sum();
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
            total_hours,
            billable_hours,
            non_billable_hours,
            billable_pct,
            projects,
        });
    }

    pub(super) fn recompute_vacation_summary(&mut self) {
        let year = self.vacation.year;
        let (expected_per_day, task_ids, total_holiday_days, carryover) =
            match self.impersonated_member() {
                Some(member) => (
                    member.expected_hours_per_day(self.settings.total_weekly_hours),
                    member.holiday_task_ids.clone(),
                    member.effective_holiday_days_for(year, self.settings.total_weekly_hours),
                    member.carryover.get(&year).cloned(),
                ),
                None => (
                    self.settings.expected_hours_per_day(),
                    self.settings.holiday_task_ids.clone(),
                    self.settings.effective_holiday_days_for(year),
                    self.settings.carryover.get(&year).cloned(),
                ),
            };
        let today = self.now.date();

        // Single pass: parse the date once per entry and bucket into used vs booked.
        let entries = &self.vacation.entries;
        let (used_days, booked_days) = entries
            .iter()
            .filter(|e| task_ids.contains(&e.task.id))
            .filter_map(|e| {
                Date::parse_iso(&e.spent_date)
                    // M1-F3: guard against divide-by-zero when expected_per_day is 0
                    // (e.g. 0% work percentage) — return 0 days rather than Infinity.
                    .map(|d| {
                        (
                            d,
                            if expected_per_day > 0.0 {
                                e.hours / expected_per_day
                            } else {
                                0.0
                            },
                        )
                    })
            })
            .fold((0.0_f64, 0.0_f64), |(used, booked), (d, days)| {
                if d <= today {
                    (used + days, booked)
                } else {
                    (used, booked + days)
                }
            });

        let total_days = total_holiday_days;
        let days_remaining = total_days - used_days - booked_days;
        let carryover_days = carryover.map_or(0.0, |c| {
            if expected_per_day > 0.0 {
                c.holiday_hours / expected_per_day
            } else {
                0.0
            }
        });

        self.vacation.summary = Some(VacationSummary {
            used_days,
            booked_days,
            days_remaining,
            total_days,
            carryover_days,
        });
    }

    pub(super) fn recompute_project_options(&mut self) {
        self.cached_project_options = self.favorites.sorted_options(&self.assignments);
    }

    pub(super) fn recompute_expected_hours(&mut self) {
        let d = self.current_date;
        let wd = d.weekday().days_from_monday();
        if wd >= 5 {
            self.cached_expected_hours = 0.0;
            return;
        }
        let epd = self.settings.expected_hours_per_day();
        for h in &crate::holidays::swiss_public_holidays(d.year()) {
            if h.date == d {
                self.cached_expected_hours = epd - h.credit_hours(epd);
                return;
            }
        }
        self.cached_expected_hours = epd;
    }

    pub(super) fn recompute_task_list(&mut self) {
        let mut tasks: Vec<(i64, String, String)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for pa in self.assignments.iter().filter(|p| p.is_active) {
            for ta in pa.task_assignments.iter().filter(|t| t.is_active) {
                if seen.insert(ta.task.id) {
                    tasks.push((
                        ta.task.id,
                        ta.task.name.clone(),
                        format!("{} — {}", pa.client.name, pa.project.name),
                    ));
                }
            }
        }
        tasks.sort_by(|a, b| a.1.cmp(&b.1));
        self.settings_form.cached_task_list = tasks;
    }

    pub(super) fn load_project_tracking_task(&self) -> Task<Message> {
        use super::project_tracking::ProjectTrackingMsg;
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let year = self.project_tracking.year;
        let r#gen = self.project_tracking_gen;

        let from = format!("{year}-01-01");
        let today = self.now.date();
        let to = balance_end_for_year(year, today).iso();

        // Collect all project IDs from this year's budgets.
        let all_project_ids: std::collections::HashSet<i64> = self
            .project_tracking
            .budgets
            .budgets_for(year)
            .iter()
            .flat_map(|b| b.project_ids.iter().copied())
            .collect();

        let user_id = self.harvest_user_id;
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
                .filter(|id| Some(*id) != user_id)
                .collect()
        } else {
            Vec::new()
        };
        Task::perform(
            async move {
                let mut all_entries = client
                    .list_all_time_entries(user_id, &from, &to)
                    .await
                    .map_err(|e| super::report(&e))?;
                for member_id in member_ids {
                    let theirs = client
                        .list_all_time_entries(Some(member_id), &from, &to)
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
            move |result| {
                Message::ProjectTracking(ProjectTrackingMsg::EntriesLoaded(r#gen, result))
            },
        )
    }

    /// Fetches the user's project assignments and the budget report. A 403 on
    /// either (no permission for reports) yields `Ok(None)`.
    pub(super) fn load_managed_budgets_task(&self) -> Task<Message> {
        use super::project_tracking::ProjectTrackingMsg;
        use crate::harvest::client::HarvestError;
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let r#gen = self.managed_budgets_gen;
        Task::perform(
            async move {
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
            move |result| {
                Message::ProjectTracking(ProjectTrackingMsg::ManagedLoaded(r#gen, result))
            },
        )
    }

    /// One task per managed budget computing its per-person split; at most
    /// three run their Harvest requests concurrently.
    pub(super) fn load_managed_splits_task(&self) -> Task<Message> {
        use super::project_tracking::ProjectTrackingMsg;
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let r#gen = self.managed_budgets_gen;
        let user_id = self.harvest_user_id;
        let today = self.now.date();
        let month_start = today.shift_month(0).unwrap_or(today).iso();
        let permits = std::sync::Arc::new(tokio::sync::Semaphore::new(3));
        Task::batch(self.project_tracking.managed.iter().map(|m| {
            let client = client.clone();
            let permits = std::sync::Arc::clone(&permits);
            let project_id = m.project_id;
            let by_task = m.budget_by == "task";
            let from = m.is_monthly.then(|| month_start.clone());
            let spent = m.spent_hours;
            let personal = m.personal;
            Task::perform(
                async move {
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
                        .list_all_project_time_entries(project_id, from.as_deref())
                        .await
                        .map_err(|e| super::report(&e))?;
                    if personal {
                        // Only the user's own hours count against a personal
                        // budget; there is no Harvest total to scale to.
                        entries.retain(|e| user_id.is_none_or(|id| e.user.id == id));
                        return Ok(super::budget_split::compute_person_split(
                            &entries, None, None, user_id, 4,
                        ));
                    }
                    Ok(super::budget_split::compute_person_split(
                        &entries,
                        counted_tasks.as_ref(),
                        Some(spent),
                        user_id,
                        4,
                    ))
                },
                move |result| {
                    Message::ProjectTracking(ProjectTrackingMsg::SplitLoaded(
                        r#gen, project_id, result,
                    ))
                },
            )
        }))
    }

    pub(super) fn recompute_project_tracking_summaries(&mut self) {
        let year = self.project_tracking.year;
        let entries = &self.project_tracking.entries;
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

    /// Drops loaded manual-budget entries and summaries after a team setting
    /// changed (team lead mode, member list), so "Me + team" budgets reload
    /// with the current members the next time the Projects page opens.
    pub(super) fn invalidate_project_tracking_entries(&mut self) {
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
    entries: Vec<crate::harvest::models::TimeEntry>,
) -> Vec<crate::harvest::models::TimeEntry> {
    let mut seen = std::collections::HashSet::new();
    entries.into_iter().filter(|e| seen.insert(e.id)).collect()
}

// ── Budget summary computation (pure, testable) ────────────────────────────

pub(super) fn compute_budget_summaries(
    budgets: &[crate::state::project_budgets::ProjectBudget],
    entries: &[crate::harvest::models::TimeEntry],
    current_user_id: Option<i64>,
) -> Vec<super::project_tracking::BudgetSummary> {
    budgets
        .iter()
        .map(|budget| {
            let counted: Vec<crate::harvest::models::TimeEntry> = entries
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
                .filter(|e| budget.task_ids.is_empty() || budget.task_ids.contains(&e.task.id))
                .map(|e| e.hours)
                .sum();
            let task_filter: Option<std::collections::HashSet<i64>> =
                (!budget.task_ids.is_empty()).then(|| budget.task_ids.iter().copied().collect());
            let split = super::budget_split::compute_person_split(
                &counted,
                task_filter.as_ref(),
                None,
                current_user_id,
                4,
            );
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

// ── Vacation entry builder (pure, testable) ─────────────────────────────────

/// Why a vacation booking range was rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(crate) enum VacationEntriesError {
    #[error("Dates must be in the year {vacation_year}.")]
    WrongYear { vacation_year: i32 },
    #[error("From date must be before or equal to To date.")]
    FromAfterTo,
    #[error("No workdays in selected range (weekends and holidays excluded).")]
    NoWorkdays,
}

pub(super) fn build_vacation_entries(
    from: Date,
    to: Date,
    vacation_year: i32,
    hours: f64,
    project_id: i64,
    task_id: i64,
) -> Result<Vec<crate::harvest::models::CreateTimeEntry>, VacationEntriesError> {
    use crate::time::Weekday;

    if from.year() != vacation_year || to.year() != vacation_year {
        return Err(VacationEntriesError::WrongYear { vacation_year });
    }
    if from > to {
        return Err(VacationEntriesError::FromAfterTo);
    }

    let holidays = swiss_public_holidays(from.year());
    let mut entries = Vec::new();
    let mut d = from;
    while d <= to {
        let is_weekend = matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday);
        let is_holiday = holidays.iter().any(|h| h.date == d);
        if !is_weekend && !is_holiday {
            entries.push(crate::harvest::models::CreateTimeEntry {
                project_id,
                task_id,
                spent_date: d.iso(),
                hours: Some(hours),
                notes: None,
            });
        }
        let Some(next) = d.add_days(1) else {
            break;
        };
        d = next;
    }
    if entries.is_empty() {
        return Err(VacationEntriesError::NoWorkdays);
    }
    Ok(entries)
}

/// The last date entries count toward `year`'s balance: `today` for the
/// current year, since only its elapsed portion has happened, and Dec 31
/// for any other year — a past year is fully elapsed, and a future year
/// hasn't started yet so there is no partial "elapsed portion" to clamp to
/// (using `today`, which isn't even in that year, would wrongly exclude
/// every entry booked in it, e.g. pre-booked future vacation).
pub(super) fn balance_end_for_year(year: i32, today: Date) -> Date {
    if year == today.year() {
        today
    } else {
        Date::new(year, 12, 31).unwrap_or(today)
    }
}

/// Inputs of [`year_balance_and_holidays`].
#[derive(Clone, Copy)]
pub(super) struct YearBalanceRequest<'a> {
    pub(super) all_entries: &'a [crate::harvest::models::TimeEntry],
    pub(super) year: i32,
    pub(super) balance_end: Date,
    pub(super) effective_start: Option<Date>,
    pub(super) expected_hours_per_day: f64,
    pub(super) public_holidays: &'a [crate::holidays::PublicHoliday],
    pub(super) carryover: f64,
    pub(super) adj_total: f64,
    pub(super) holiday_task_ids: &'a [i64],
    pub(super) total_holiday_days: f64,
}

/// Shared YTD balance + holiday-stats computation used by both the current
/// year's stats page (`load_stats_task`) and the background carryover-sync
/// task (`load_carryover_sync_task`), which had drifted into two
/// independently-maintained copies of the same calculation.
pub(super) fn year_balance_and_holidays(
    request: YearBalanceRequest<'_>,
) -> (crate::stats::YearBalance, crate::stats::HolidayStats) {
    let YearBalanceRequest {
        all_entries,
        year,
        balance_end,
        effective_start,
        expected_hours_per_day,
        public_holidays,
        carryover,
        adj_total,
        holiday_task_ids,
        total_holiday_days,
    } = request;
    let balance_end_str = balance_end.iso();
    let ytd_entries: Vec<_> = all_entries
        .iter()
        .filter(|e| e.spent_date.as_str() <= balance_end_str.as_str())
        .cloned()
        .collect();
    let balance = year_to_date_balance(YearBalanceInput {
        entries: &ytd_entries,
        year,
        effective_start,
        expected_hours_per_day,
        public_holidays,
        carryover_hours: carryover,
        manual_adjustments_hours: adj_total,
        as_of: balance_end,
    });
    let holidays = crate::stats::holiday_stats(
        all_entries,
        year,
        holiday_task_ids,
        total_holiday_days,
        expected_hours_per_day,
    );
    (balance, holidays)
}

/// M1-F4: Compute month summaries using only entries up to `balance_end`
/// (YTD-capped view).  The caller may pass the full `all_entries` slice;
/// this function applies the `≤ balance_end` filter internally so that
/// future entries in the current year do not inflate past-month totals.
///
/// Extracted from the `load_stats_task` closure so it can be unit-tested
/// without an async client.
pub(super) fn month_summaries_ytd(
    all_entries: &[crate::harvest::models::TimeEntry],
    year: i32,
    effective_start: Option<Date>,
    expected_per_day: f64,
    public_holidays: &[crate::holidays::PublicHoliday],
    balance_end: Date,
) -> Vec<crate::stats::MonthSummary> {
    let balance_end_str = balance_end.iso();
    let ytd_entries: Vec<_> = all_entries
        .iter()
        .filter(|e| e.spent_date.as_str() <= balance_end_str.as_str())
        .cloned()
        .collect();
    crate::stats::month_summaries(
        &ytd_entries,
        year,
        effective_start,
        expected_per_day,
        public_holidays,
        balance_end,
    )
}

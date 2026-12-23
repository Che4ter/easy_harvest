use super::account::{AccountRequest, Retry};
use super::{
    AssignmentsLoad, BookingsMsg, CurrentUserInfo, Date, EasyHarvest, InstallError, ManagedLoad,
    Message, Page, Task, TeamMsg, UnsubmittedMsg, UpdateState, WorkDayEditState, window,
};

// ── Date picker state ───────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct DatePickerState {
    pub open: bool,
    pub month: Date,
}

impl DatePickerState {
    pub fn new(month: Date) -> Self {
        Self { open: false, month }
    }
}

// ── NavMsg ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum NavMsg {
    PageChanged(Page),
    DatePrev,
    DateNext,
    DateToday,
    DatePickerToggle,
    DatePickerMonthPrev,
    DatePickerMonthNext,
    DatePickerSelect(Date),
}

// ── Update ────────────────────────────────────────────────────────────────────

impl EasyHarvest {
    /// Handles `message`. The midnight split runs before it; the day view moves to the new day
    /// only after it, so a click acts on the day the user saw.
    pub(crate) fn update(&mut self, message: Message) -> Task<Message> {
        let task = if self.is_setup_open() {
            self.update_in_setup(message)
        } else {
            self.update_by_clock(message)
        };
        let setup = self.follow_setup();
        // Any message can change the settings and the team: a save also takes over what another
        // computer wrote.
        let left = self.leave_removed_member();
        self.close_question_without_entry();
        let vacation = self.follow_vacation_scopes();
        let directory = self.follow_directory();
        let update = self.follow_update_channel();
        let bookings = self.follow_stale_bookings();
        let leave = self.leave_when_done();
        Task::batch([
            task, setup, left, vacation, directory, update, bookings, leave,
        ])
    }

    fn update_by_clock(&mut self, message: Message) -> Task<Message> {
        let Some(previous) = self.refresh_now() else {
            return self.handle(message);
        };
        // A planned pensum may be in force now, and other computers were used meanwhile.
        let arrived = self.follow_other_computers();
        // A page whose question is about nothing any more is not busy.
        self.close_question_without_entry();
        if matches!(message, Message::Nav(NavMsg::PageChanged(_))) {
            self.pensum.tell_loss_again();
        }
        // Planned vacation turns into used vacation, and so on.
        self.mark_booked_pages_stale();
        let may_follow = self.shows_idle_day(previous) && !chooses_date(&message);
        let idle_pages = self.idle_pages_of(previous.year());
        let task = self.handle(message);
        let follow = if may_follow {
            self.follow_midnight(previous)
        } else {
            Task::none()
        };
        let year = self.follow_new_year(previous, &idle_pages);
        let jobs = self.start_jobs_of_new_day();
        let balances = self.reload_changed_balances(&arrived);
        Task::batch([task, follow, year, self.reload_stale_page(), jobs, balances])
    }

    pub(super) fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            // ── Navigation / Date ──
            Message::Nav(msg) => {
                self.say_closed_lines_again();
                self.update_navigation(msg)
            }

            // ── Entries / Timer ──
            Message::Entry(msg) => self.update_entries(*msg),

            // ── Work Day ──
            Message::WorkDay(msg) => self.update_work_day(msg),

            // ── Settings ──
            Message::Settings(msg) => self.update_settings(msg),
            Message::Connect(msg) => self.update_connect(msg),
            Message::Setup(msg) => self.update_setup(msg),
            Message::OfAccount(account, answer) if self.is_account_in_use(account) => {
                self.handle(*answer)
            }

            // ── Vacation ──
            Message::Vacation(msg) => self.update_vacation(msg),

            // ── Billable ──
            Message::Billable(msg) => self.update_billable(msg),

            // ── Project Tracking ──
            Message::ProjectTracking(msg) => self.update_project_tracking(msg),

            // ── Bookings ──
            Message::Bookings(msg) => self.update_bookings(msg),

            // ── Team ──
            Message::Team(msg) => self.update_team(msg),

            // ── Pensum history ──
            Message::Pensum(msg) => self.update_pensum(msg),
            Message::ExtraVacation(msg) => self.update_extra_vacation(msg),
            Message::CarryoverComputed(who, number, result) => {
                self.on_carryover_computed(who, number, result)
            }

            // ── Unsubmitted-weeks warning ──
            Message::Unsubmitted(msg) => self.update_unsubmitted(msg),

            // ── Stats ──
            Message::Stats(msg) => self.update_stats(msg),

            // ── Current user ──
            Message::LoadProfile => self.load_profile(),
            Message::CurrentUserLoaded(result) => self.on_current_user_loaded(result),

            // ── Small inline arms ──
            #[expect(
                clippy::match_same_arms,
                reason = "unrelated messages that happen to share a body; merging them hides the dispatch"
            )]
            Message::FontLoaded(_) => Task::none(),

            Message::TabPressed { shift } => {
                if shift {
                    iced::widget::operation::focus_previous()
                } else {
                    iced::widget::operation::focus_next()
                }
            }

            Message::TrayReady => {
                self.window.tray_available = true;
                Task::none()
            }

            // A window that is closed already stays so: GNOME takes the icons away on its lock
            // screen, too, and brings them back.
            Message::TrayHidden => {
                self.window.tray_available = false;
                Task::none()
            }

            Message::OfAccount(account, answer) => {
                self.on_answer_of_left_account(account, &answer);
                Task::none()
            }

            Message::TrayMenuRefreshed => Task::none(),

            Message::TrayUnavailable => self.on_tray_unavailable(),

            Message::QuitApp => self.quit(),

            Message::Leaving(msg) => self.update_leaving(msg),

            Message::TrayToggle => self.on_tray_toggle(),

            Message::WindowDrawn => self.on_window_drawn(),

            Message::WindowIdReceived(id) => {
                self.window_id = id;
                Task::none()
            }

            Message::WindowRescaled(id) => {
                // Nudge the window by 1px so winit emits a Resized event and
                // iced reconfigures the surface for the new scale factor.
                window::size(id).then(move |size| {
                    let nudged = iced::Size::new(size.width + 1.0, size.height);
                    window::resize(id, nudged)
                        .chain(Task::done(Message::WindowSizeRestore(id, size)))
                })
            }

            Message::WindowSizeRestore(id, size) => window::resize(id, size),

            Message::WindowCloseRequested(id) => {
                self.connect.start_over();
                if self.window.tray_available {
                    // Close the window but keep the process alive (tray stays).
                    self.window_id = None;
                    self.window.visible = false;
                    window::close(id)
                } else {
                    self.quit()
                }
            }

            Message::UpdateCheckResult(channel, result) => {
                self.on_update_check_result(channel, result);
                Task::none()
            }

            Message::NoticeClosed(notice) => {
                self.on_notice_closed(notice);
                Task::none()
            }

            Message::TestVersionsToggled(on) => self.on_test_versions_toggled(on),

            Message::OpenReleases => {
                if let Err(e) = open::that_detached(self.update_state.release_page()) {
                    tracing::warn!(error = %e, "could not open the page of the release");
                }
                Task::none()
            }

            Message::StartUpdate => self.on_update_pressed(),

            Message::UpdateDownloaded(result) => self.on_update_downloaded(result),

            Message::UpdateInstalled(result) => self.on_update_installed(result),
        }
    }

    /// Stores the user and starts the page load plus the background carryover jobs, unsubmitted check, company and budget loads.
    fn on_current_user_loaded(&mut self, result: Result<CurrentUserInfo, String>) -> Task<Message> {
        self.account_requests.running.remove(&AccountRequest::User);
        self.note_repeated("Could not load user profile", &result);
        match result {
            Ok(info) => {
                let known = self.harvest_user_id == Some(info.id);
                self.harvest_user_id = Some(info.id);
                self.harvest_user_is_admin = info.is_admin;
                self.bookings.own_name = Some(info.name.clone()).filter(|name| !name.is_empty());
                if self.connect.connected_as.is_none() {
                    self.connect.connected_as = Some(info.name).filter(|name| !name.is_empty());
                }
                if known {
                    // A second load asked for the profile while the first request ran.
                    return Task::none();
                }
                if self.is_setup_open() {
                    return self.load_for_setup();
                }
                self.load_for_user()
            }
            Err(e) => {
                self.loading = false;
                // The assignments are asked for only once the user is known.
                if self.assignments_load == AssignmentsLoad::Waiting {
                    self.assignments_load = AssignmentsLoad::Failed(e.clone());
                }
                self.budgets_without_user(&e);
                Task::none()
            }
        }
    }

    /// Loads everything that needs the user.
    pub(super) fn load_for_user(&mut self) -> Task<Message> {
        // Now that the user ID is known, (re-)dispatch the load
        // for whichever page is currently active — this covers
        // both the startup load (initial page is always Day)
        // and any page the user navigated to while this fetch
        // was still in flight (see the PageChanged deferral).
        // A page that has nothing to load, like the settings, does not end the wait.
        self.loading = false;
        let company = self.load_company_task();
        // The day page loads them itself; the settings list the tasks too.
        let has_assignments = self.assignments_load == AssignmentsLoad::Loaded;
        let assignments = if self.page == Page::Day || has_assignments {
            Task::none()
        } else {
            self.assignments_gen += 1;
            self.load_assignments_task()
        };
        Task::batch([
            assignments,
            self.dispatch_page_load(&self.page.clone()),
            self.start_carryover_jobs(),
            self.update_unsubmitted(UnsubmittedMsg::Check { force: true }),
            self.for_account(AccountRequest::Company, company),
            // Background: budgets, so the entry form can show
            // what's left on the selected project.
            if self.project_tracking.managed.is_empty()
                && self.project_tracking.managed_load != ManagedLoad::Loading
            {
                self.start_managed_budgets_load()
            } else {
                Task::none()
            },
        ])
    }

    /// Marks the tray unavailable and reopens the window if it was closed under the assumption
    /// that the tray worked, so that the app remains reachable.
    fn on_tray_unavailable(&mut self) -> Task<Message> {
        self.window.tray_available = false;
        self.open_window_if_closed()
    }

    /// Focuses the window, or reopens it with an unsubmitted check when it was closed. Other
    /// computers may have been used while it was away.
    fn on_tray_toggle(&mut self) -> Task<Message> {
        let is_setup = self.is_setup_open();
        let followed = if is_setup {
            Task::none()
        } else {
            self.follow_other_computers_on_page()
        };
        let was_open = self.window_id.is_some();
        let window = self.show_window();
        let shown = if was_open || is_setup {
            window
        } else {
            // A timer may have been started or stopped elsewhere meanwhile.
            let day = if self.page == Page::Day && self.harvest_user_id.is_some() {
                self.reload_day()
            } else {
                Task::none()
            };
            Task::batch([
                window,
                self.update_unsubmitted(UnsubmittedMsg::Check { force: false }),
                day,
            ])
        };
        let setup = if is_setup {
            self.resume_setup()
        } else {
            Task::none()
        };
        let profile = self.retry_profile(Retry::Now);
        Task::batch([followed, setup, shown, profile])
    }

    /// Verifies the checksum, then installs, unless something has to end first.
    pub(super) fn on_update_downloaded(
        &mut self,
        result: Result<Vec<u8>, String>,
    ) -> Task<Message> {
        let UpdateState::Downloading { tag, assets } = &self.update_state else {
            return Task::none();
        };
        let (tag, assets) = (tag.clone(), assets.clone());
        match result {
            Ok(bytes) => {
                if !easy_harvest_update::installer::verify_checksum(&bytes, &assets.expected_sha256)
                {
                    self.update_state = UpdateState::Failed {
                        reason:
                            "Downloaded update failed verification — try again or download manually"
                                .into(),
                        tag,
                        assets,
                    };
                    return Task::none();
                }
                if self.must_update_wait() {
                    self.leaving.keep_update(bytes);
                    return Task::none();
                }
                self.install_update(bytes)
            }
            Err(reason) => {
                self.update_state = UpdateState::Failed {
                    reason,
                    tag,
                    assets,
                };
                Task::none()
            }
        }
    }

    /// Installs the checked `bytes` and relaunches on the blocking pool.
    pub(super) fn install_update(&mut self, bytes: Vec<u8>) -> Task<Message> {
        let UpdateState::Downloading { tag, assets } = &self.update_state else {
            return Task::none();
        };
        self.update_state = UpdateState::Installing {
            tag: tag.clone(),
            assets: assets.clone(),
        };
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    easy_harvest_update::installer::install_and_relaunch(&bytes)
                })
                .await
                .unwrap_or_else(|e| install_join_failure(&e))
            },
            Message::UpdateInstalled,
        )
    }

    /// Ends the app for the new version, or says what the user can do now.
    fn on_update_installed(&mut self, result: Result<(), InstallError>) -> Task<Message> {
        let Err(e) = result else {
            return iced::exit();
        };
        let next = match (e, &self.update_state) {
            // The new version is in place already: another download would be wrong.
            (InstallError::RelaunchFailed(reason), UpdateState::Installing { tag, .. }) => {
                UpdateState::InstalledNeedsManualRestart {
                    tag: tag.clone(),
                    reason,
                }
            }
            (InstallError::NotAllowed, UpdateState::Installing { tag, .. }) => {
                UpdateState::AvailableByHand { tag: tag.clone() }
            }
            // The old version is still in place, so "Update now" can try again.
            (InstallError::ReplaceFailed(reason), UpdateState::Installing { tag, assets }) => {
                UpdateState::Failed {
                    reason,
                    tag: tag.clone(),
                    assets: assets.clone(),
                }
            }
            _ => return Task::none(),
        };
        self.update_state = next;
        Task::none()
    }

    // ── Navigation / Date ────────────────────────────────────────────────────

    /// After an answer for `page`: ends "Loading…", unless the open page waits for its own answer.
    /// Viewing a member loads three pages at once.
    pub(super) fn end_loading(&mut self, page: &Page) {
        let has_own_answer = matches!(self.page, Page::Day | Page::Stats | Page::Vacation);
        if self.page == *page || !has_own_answer {
            self.loading = false;
        }
    }

    /// Fire the background load task appropriate for `page`, bumping that
    /// page's generation counter so stale in-flight responses are discarded.
    /// Without a known user the load asks for the profile instead (see
    /// `own_requests`), which dispatches this again.
    pub(super) fn dispatch_page_load(&mut self, page: &Page) -> Task<Message> {
        match page {
            Page::Day => {
                self.loading = self.client.is_some();
                self.entries_gen += 1;
                self.assignments_gen += 1;
                Task::batch([self.load_entries_task(), self.load_assignments_task()])
            }
            Page::Stats => {
                self.loading = self.client.is_some();
                self.stats_gen += 1;
                self.load_stats_task()
            }
            Page::Settings => Task::none(),
            Page::Vacation => {
                let reload = self.vacation.entries.is_empty() || self.vacation.stale;
                if reload && self.client.is_some() {
                    self.vacation.stale = false;
                    self.loading = true;
                    self.vacation_gen += 1;
                    self.load_vacation_task()
                } else {
                    self.loading = false;
                    // The vacation tasks or the pensum may have changed.
                    if self.vacation.summary.is_some() {
                        self.recompute_vacation_summary();
                    }
                    Task::none()
                }
            }
            Page::Billable => {
                let reload = self.billable.entries.is_empty() || self.billable.stale;
                if reload && self.client.is_some() {
                    self.billable.stale = false;
                    self.loading = true;
                    self.billable_gen += 1;
                    self.load_billable_task()
                } else {
                    Task::none()
                }
            }
            Page::ProjectTracking => {
                let year = self.project_tracking.year;
                let stale = std::mem::take(&mut self.project_tracking.stale);
                let manual = if (self.project_tracking.entries.is_empty() || stale)
                    && self.client.is_some()
                    && !self.project_tracking.budgets.budgets_for(year).is_empty()
                {
                    self.loading = true;
                    self.project_tracking_gen += 1;
                    self.load_project_tracking_task()
                } else {
                    Task::none()
                };
                let managed = if stale
                    || (self.project_tracking.managed.is_empty()
                        && self.project_tracking.managed_load != ManagedLoad::Loading)
                {
                    self.start_managed_budgets_load()
                } else {
                    Task::none()
                };
                Task::batch([manual, managed])
            }
            Page::Bookings => self.open_bookings(),
            Page::Team => {
                // Team page tracks loading per-member (`TeamMemberStats::loading`),
                // not via the global `self.loading` flag, so we don't set it here —
                // nothing would ever clear it (`MemberStatsLoaded` only clears the
                // per-member flag), and doing so would leave a stuck global spinner
                // whenever this arm runs after a deferred `CurrentUserLoaded`.
                self.update_team(TeamMsg::Refresh)
            }
        }
    }

    /// Switches the page, dismissing open forms, and loads its data; the load waits until the current user is known.
    pub(super) fn on_page_changed(&mut self, page: Page) -> Task<Message> {
        let is_own_only = matches!(
            page,
            Page::Billable | Page::ProjectTracking | Page::Bookings
        );
        if self.impersonating.is_some() && is_own_only {
            return Task::none();
        }
        // ensure the date-picker popup is always dismissed when the
        // user navigates to a new page — it is not visible on other pages.
        self.date_picker.open = false;
        self.connect.start_over();
        // dismiss work-day editor on page change
        self.work_day_edit = WorkDayEditState::default();
        // Whoever leaves the page after a log out does not want to answer, nor who opens the
        // settings from the question about the start day.
        if page != Page::Settings || self.is_start_question() {
            self.setup.step = None;
        }
        self.entry_form = None;
        self.pensum.close_lists();
        self.clear_banner();
        self.project_tracking.drag = None;
        let arrived = self.follow_other_computers();
        let jobs = self.start_due_carryover_jobs(&arrived);
        let task = if page == Page::Settings {
            // Refresh profile inputs from current settings
            self.fill_profile_form();
            self.settings_form.saved.profile = false;
            self.settings_form.data_dir_input = self.settings.data_dir.display().to_string();
            self.settings_form.saved.data_dir = false;
            self.settings_form.data_dir_note = None;
            // Loads the list of users again if that failed before.
            self.team.directory_error = None;
            Task::none()
        } else if self.client.is_some() && self.harvest_user_id.is_none() {
            // The current-user fetch hasn't resolved yet. Firing this
            // page's load now would call list_all_time_entries without
            // a user id, which for manager-role Harvest accounts
            // returns every managed user's entries instead of just
            // the current user's. Defer: CurrentUserLoaded's Ok arm
            // re-dispatches the load for whatever page is active once
            // the id is known.
            self.loading = true;
            self.load_profile()
        } else {
            self.dispatch_page_load(&page)
        };
        self.page = page;
        Task::batch([task, jobs])
    }

    pub(super) fn update_navigation(&mut self, msg: NavMsg) -> Task<Message> {
        match msg {
            NavMsg::PageChanged(page) => self.on_page_changed(page),

            NavMsg::DatePrev => {
                self.current_date = self.current_date.add_days(-1).unwrap_or(self.current_date);
                self.maybe_reload_work_day_store();
                self.recompute_expected_hours();
                self.entries.clear();
                self.entry_form = None;
                self.work_day_edit = WorkDayEditState::default();
                self.loading = self.client.is_some();
                self.entries_gen += 1;
                self.load_entries_task()
            }

            NavMsg::DateNext => {
                self.current_date = self.current_date.add_days(1).unwrap_or(self.current_date);
                self.maybe_reload_work_day_store();
                self.recompute_expected_hours();
                self.entries.clear();
                self.entry_form = None;
                self.work_day_edit = WorkDayEditState::default();
                self.loading = self.client.is_some();
                self.entries_gen += 1;
                self.load_entries_task()
            }

            NavMsg::DateToday => {
                self.current_date = self.now.date();
                self.maybe_reload_work_day_store();
                self.recompute_expected_hours();
                self.entries.clear();
                self.entry_form = None;
                self.work_day_edit = WorkDayEditState::default();
                self.loading = self.client.is_some();
                self.entries_gen += 1;
                self.load_entries_task()
            }

            NavMsg::DatePickerToggle => {
                self.date_picker.open = !self.date_picker.open;
                self.date_picker.month = self.current_date;
                Task::none()
            }

            NavMsg::DatePickerMonthPrev => {
                // Out of range: the view stays on the current month.
                if let Some(prev) = self.date_picker.month.shift_month(-1) {
                    self.date_picker.month = prev;
                }
                Task::none()
            }

            NavMsg::DatePickerMonthNext => {
                // Out of range: the view stays on the current month.
                if let Some(next) = self.date_picker.month.shift_month(1) {
                    self.date_picker.month = next;
                }
                Task::none()
            }

            NavMsg::DatePickerSelect(date) => {
                self.date_picker.open = false;
                self.current_date = date;
                self.maybe_reload_work_day_store();
                self.recompute_expected_hours();
                self.entries.clear();
                self.entry_form = None;
                self.work_day_edit = WorkDayEditState::default();
                self.loading = self.client.is_some();
                self.entries_gen += 1;
                self.load_entries_task()
            }
        }
    }
}

/// The message itself moves the day view, so the view does not move again after it.
fn chooses_date(message: &Message) -> bool {
    matches!(
        message,
        Message::Nav(
            NavMsg::DatePrev | NavMsg::DateNext | NavMsg::DateToday | NavMsg::DatePickerSelect(_)
        ) | Message::Bookings(BookingsMsg::DayOpened(_))
    )
}

/// Maps a failed `spawn_blocking` join to the retryable install error.
///
/// A `JoinError` means the blocking task panicked or was cancelled. We cannot
/// know whether the replace itself happened, so treat it as the retryable case
/// (safe default: the file swap can be redone).
pub(super) fn install_join_failure(
    e: &tokio::task::JoinError,
) -> Result<(), easy_harvest_update::installer::InstallError> {
    Err(easy_harvest_update::installer::InstallError::ReplaceFailed(
        super::report(e),
    ))
}

use std::sync::mpsc::{Receiver, Sender, channel};

use super::*;
use crate::app::drawn::Typing;
use crate::app::harvest_stub::{NOBODY, connected, messages, messages_and_exit, run};
use crate::app::{Change, NavMsg, Page, SettingsMsg};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_store::token::fake::MemoryStore;

/// The credential store of a system that asks the user for a password first.
struct Locked {
    store: MemoryStore,
    unlocked: Mutex<Receiver<()>>,
}

impl Locked {
    fn new() -> (Sender<()>, Self) {
        let (unlock, unlocked) = channel();
        let store = MemoryStore::with_token("cake-is-a-lie");
        let unlocked = Mutex::new(unlocked);
        (unlock, Self { store, unlocked })
    }

    fn wait(&self) {
        self.unlocked.lock().unwrap().recv().unwrap();
    }
}

impl CredentialStore for Locked {
    fn get(&self) -> keyring::Result<ApiToken> {
        self.wait();
        self.store.get()
    }

    fn set(&self, token: &ApiToken) -> keyring::Result<()> {
        self.wait();
        self.store.set(token)
    }

    fn delete(&self) -> keyring::Result<()> {
        self.wait();
        self.store.delete()
    }
}

fn show(app: &mut EasyHarvest, page: Page) {
    drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
}

#[tokio::test]
async fn the_window_goes_on_while_the_credential_store_asks_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.off_thread.is_real = true;
    let (unlock, locked) = Locked::new();
    app.off_thread.credentials = Arc::new(locked);
    show(&mut app, Page::Settings);

    let log_out = app.update(Message::Settings(SettingsMsg::Disconnect));
    assert!(app.client.is_some(), "it is not done yet");
    // What comes meanwhile, as from the tray menu, is handled after it, in its order.
    show(&mut app, Page::Vacation);
    show(&mut app, Page::Billable);
    assert_eq!(app.page, Page::Settings);

    unlock.send(()).unwrap();
    for message in messages(log_out).await {
        drop(app.update(message));
    }
    assert!(app.client.is_none());
    assert_eq!(app.page, Page::Billable);
    assert!(app.off_thread.held.is_empty() && app.off_thread.phase == Phase::Idle);
}

/// Otherwise the change would be in the old folder only.
#[tokio::test]
async fn what_is_saved_during_the_copy_of_the_folder_goes_into_the_new_one() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = connected(old.path(), NOBODY);
    app.setup.pointer = old.path().join("bootstrap.json");
    app.off_thread.is_real = true;
    assert!(app.save_settings_or_warn());
    app.settings_form.data_dir_input = new.path().display().to_string();
    let copy = app.update(Message::Settings(SettingsMsg::SaveDataDir));
    assert_eq!(app.settings.data_dir, old.path());
    drop(app.update(Message::WorkDay(WorkDayMsg::Start)));

    for message in messages(copy).await {
        run(&mut app, message).await;
    }
    assert_eq!(app.settings.data_dir, new.path());
    assert!(!old.path().join("work_days").exists());
    let month = new.path().join("work_days").join("2025-01.json");
    assert!(month.exists(), "{:?}", app.notices.text());
}

/// Nobody would answer the messages any more.
#[tokio::test]
async fn work_that_fails_does_not_stop_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.off_thread.is_real = true;
    for opens_page in [false, true] {
        app.connect.connecting = true;
        app.off_thread(
            Kind::CredentialStore,
            || panic!("the cake is a lie"),
            |_, ()| Task::none(),
        );
        let work = app.start_work();
        if opens_page {
            show(&mut app, Page::Vacation);
        }
        for message in messages(work).await {
            drop(app.update(message));
        }
        assert!(!app.connect.connecting);
        if opens_page {
            assert_eq!(app.page, Page::Vacation);
        } else {
            let told = app.notices.text().unwrap();
            assert!(told.starts_with("Something went wrong"), "{told}");
        }
    }
}

/// The question for the password can stay open for a whole night.
#[test]
fn the_ticks_of_the_clock_do_not_pile_up() {
    let mut off_thread = OffThread::new(Arc::new(MemoryStore::default()));
    let tick = || Message::WorkDay(WorkDayMsg::Tick);
    for message in [tick(), Message::QuitApp, tick(), tick()] {
        off_thread.hold(message);
    }
    assert_eq!(off_thread.held.len(), 2);
}

#[test]
fn the_result_of_the_work_is_not_in_the_log() {
    let token = ApiToken::new("cake-is-a-lie");
    let then = Box::new(move |app: &mut EasyHarvest| {
        app.connect.saved_token = token;
        Task::none()
    });
    let done = Message::WorkDone(WorkDone::new(Some(then)));
    assert_eq!(format!("{done:?}"), "WorkDone(WorkDone { .. })");
}

/// An app whose data folder is about to be copied, with the settings page open. The second value is
/// the copy, which goes on when its messages are handled.
fn copying(old: &std::path::Path, new: &std::path::Path) -> (EasyHarvest, Task<Message>) {
    let mut app = connected(old, NOBODY);
    app.setup.pointer = old.join("bootstrap.json");
    assert!(app.save_settings_or_warn());
    show(&mut app, Page::Settings);
    app.settings_form.weekly_hours_input = "4".into();
    app.settings_form.data_dir_input = new.display().to_string();
    app.off_thread.is_real = true;
    let copy = app.update(Message::Settings(SettingsMsg::SaveDataDir));
    (app, copy)
}

/// Each letter would be typed into the text of before, and only the last one stay.
#[tokio::test]
async fn the_window_takes_no_input_while_the_folder_is_copied() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, copy) = copying(old.path(), new.path());
    let mut window = Typing::new().await;
    window.click_into(&app, "4");
    window.type_letter(&mut app, "1");
    for key in [
        Message::TabPressed { shift: false },
        Message::Setup(SetupMsg::Next),
    ] {
        drop(app.update(key));
    }
    assert!(app.off_thread.held.is_empty(), "{:?}", app.off_thread.held);
    assert_eq!(app.settings_form.weekly_hours_input, "4");
    let notice = app.off_thread.notice();
    assert_eq!(notice.as_deref(), Some("Changing the data folder."));

    for message in messages(copy).await {
        drop(app.update(message));
    }
    assert_eq!(app.off_thread.notice(), None);
    // The change of the folder has filled the field with what is saved.
    let saved = app.settings_form.weekly_hours_input.clone();
    window.type_letter(&mut app, "1");
    assert_eq!(app.settings_form.weekly_hours_input, format!("{saved}1"));
}

/// They come with every frame until one is answered, and each one draws the next frame.
#[test]
fn the_first_frame_is_answered_while_the_app_starts() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.off_thread.begin_start();
    assert!(app.update_schedule.is_window_awaited());
    drop(app.update(Message::WindowDrawn));
    assert!(!app.update_schedule.is_window_awaited());
    assert!(app.off_thread.held.is_empty());
}

#[tokio::test]
async fn the_app_can_be_closed_while_the_credential_store_never_answers() {
    let dir = tempfile::tempdir().unwrap();
    let close = || Message::WindowCloseRequested(iced::window::Id::unique());
    for message in [Message::QuitApp, close()] {
        let mut app = connected(dir.path(), NOBODY);
        app.off_thread.begin_start();
        assert!(messages_and_exit(app.update(message)).await.1);
    }

    let mut app = connected(dir.path(), NOBODY);
    app.off_thread.is_real = true;
    app.window.tray_available = false;
    let (_unlock, locked) = Locked::new();
    app.off_thread.credentials = Arc::new(locked);
    let _never = app.update(Message::Settings(SettingsMsg::Disconnect));
    // The token may still be removed, so the first wish waits and says so.
    assert!(!messages_and_exit(app.update(close())).await.1);
    let notice = app.off_thread.notice().unwrap();
    assert!(notice.ends_with("Quit again to close it now."), "{notice}");
    assert!(messages_and_exit(app.update(Message::QuitApp)).await.1);
}

#[tokio::test]
async fn a_wish_to_quit_is_kept_until_the_work_is_done() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, copy) = copying(old.path(), new.path());
    drop(app.update(Message::QuitApp));
    let done = messages(copy).await.remove(0);
    assert!(messages_and_exit(app.update(done)).await.1);
    assert_eq!(app.settings.data_dir, new.path());
}

/// What this session knows of `settings.json` is about the old folder.
#[test]
fn a_new_folder_gets_settings_also_when_the_old_ones_are_away() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = connected(old.path(), NOBODY);
    app.setup.pointer = old.path().join("bootstrap.json");
    assert!(app.save_settings_or_warn());
    std::fs::remove_file(old.path().join("settings.json")).unwrap();
    app.settings_form.data_dir_input = new.path().display().to_string();
    drop(app.update(Message::Settings(SettingsMsg::SaveDataDir)));
    assert_eq!(app.settings.data_dir, new.path());
    let is_there = new.path().join("settings.json").exists();
    assert!(is_there, "{:?}", app.notices.text());
}

/// Half a folder that has settings already would be taken for a whole one the next time.
#[tokio::test]
async fn the_copy_of_the_folder_is_not_cut_off() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, _copy) = copying(old.path(), new.path());
    for _ in 0..3 {
        assert!(!messages_and_exit(app.update(Message::QuitApp)).await.1);
    }
    let notice = app.off_thread.notice().unwrap();
    assert!(notice.ends_with("closes when it is done."), "{notice}");
}

#[tokio::test]
async fn a_copy_that_fails_is_told_before_the_app_quits() {
    let (old, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let file = other.path().join("file");
    std::fs::write(&file, "x").unwrap();
    let (mut app, copy) = copying(old.path(), &file.join("below"));
    drop(app.update(Message::QuitApp));
    let done = messages(copy).await.remove(0);
    assert!(!messages_and_exit(app.update(done)).await.1);
    assert!(app.notices.text().is_some());
}

/// An app that logs out while an entry is being saved and the credential store never answers.
fn logging_out(dir: &std::path::Path) -> (EasyHarvest, Sender<()>, [Task<Message>; 2]) {
    let mut app = connected(dir, NOBODY);
    app.off_thread.is_real = true;
    let entry = app.before_leaving(Change::Entry, Task::none());
    let (unlock, locked) = Locked::new();
    app.off_thread.credentials = Arc::new(locked);
    let log_out = app.update(Message::Settings(SettingsMsg::Disconnect));
    (app, unlock, [entry, log_out])
}

/// The answer to the entry is held, so the change never ends.
#[tokio::test]
async fn the_limit_for_quitting_counts_while_the_credential_store_never_answers() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _unlock, _tasks) = logging_out(dir.path());
    let ended = Message::Leaving(LeavingMsg::Finished(Change::Entry));
    drop(app.update(ended));
    drop(app.update(Message::QuitApp));
    let limit = Message::Leaving(LeavingMsg::TookTooLong(1));
    assert!(messages_and_exit(app.update(limit)).await.1);
}

#[test]
fn the_window_closes_and_opens_again_during_work() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _unlock, _tasks) = logging_out(dir.path());
    app.window.tray_available = true;
    let id = iced::window::Id::unique();
    app.window_id = Some(id);
    drop(app.update(Message::WindowCloseRequested(id)));
    assert!(app.window_id.is_none() && !app.window.visible);
    drop(app.update(Message::TrayToggle));
    assert!(app.window_id.is_some() && app.window.visible);
}

/// An app that changes to a folder with the settings of another account, whose token is never read.
fn changing_account(
    old: &std::path::Path,
    new: &std::path::Path,
) -> (EasyHarvest, Sender<()>, Task<Message>) {
    let mut there = EasyHarvest::test_instance(new);
    there.settings.account_id = "987654".into();
    assert!(there.save_settings_or_warn());
    let mut app = connected(old, NOBODY);
    app.setup.pointer = old.join("bootstrap.json");
    app.settings.account_id = "123456".into();
    assert!(app.save_settings_or_warn());
    app.settings_form.data_dir_input = new.display().to_string();
    app.off_thread.is_real = true;
    let (unlock, locked) = Locked::new();
    app.off_thread.credentials = Arc::new(locked);
    let change = app.update(Message::Settings(SettingsMsg::SaveDataDir));
    (app, unlock, change)
}

/// Nothing is copied then, only the credential store is waited for.
#[tokio::test]
async fn the_app_can_be_closed_while_the_token_for_the_new_folder_is_read() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, _unlock, change) = changing_account(old.path(), new.path());
    drop(app.update(Message::QuitApp));
    let _never = app.update(messages(change).await.remove(0));
    let notice = app.off_thread.notice().unwrap();
    assert!(notice.contains("credential store"), "{notice}");
    assert!(notice.ends_with("Quit again to close it now."), "{notice}");
    assert!(messages_and_exit(app.update(Message::QuitApp)).await.1);
}

#[tokio::test]
async fn a_window_closed_twice_during_work_opens_again_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, unlock, [_entry, log_out]) = logging_out(dir.path());
    app.window.tray_available = true;
    app.window_id = Some(iced::window::Id::unique());
    for _ in 0..2 {
        let id = app.window_id.unwrap();
        drop(app.update(Message::WindowCloseRequested(id)));
        drop(app.update(Message::TrayToggle));
    }
    let id = app.window_id.unwrap();
    drop(app.update(Message::WindowCloseRequested(id)));
    unlock.send(()).unwrap();
    for message in messages(log_out).await {
        drop(app.update(message));
    }
    assert!(!app.off_thread.is_busy() && app.window_id.is_none());
    drop(app.update(Message::TrayToggle));
    assert!(app.window_id.is_some() && app.window.visible);
}

/// The token is removed, but `settings.json` cannot be written.
#[tokio::test]
async fn settings_that_are_not_saved_are_told_before_the_app_quits() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.settings.account_id = "123456".into();
    assert!(app.save_settings_or_warn());
    app.off_thread.is_real = true;
    let log_out = app.update(Message::Settings(SettingsMsg::Disconnect));
    drop(app.update(Message::QuitApp));
    let file = dir.path().join("settings.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let done = messages(log_out).await.remove(0);
    assert!(!messages_and_exit(app.update(done)).await.1);
    assert!(app.notices.text().is_some());
}

/// Opened during work or not, an opened window looks for weeks that are not submitted.
#[tokio::test]
async fn a_window_opened_during_work_looks_for_unsubmitted_weeks_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.off_thread.is_real = true;
    app.window.tray_available = true;
    app.window_id = None;
    app.unsubmitted_checked_at = None;
    app.off_thread(Kind::CredentialStore, || (), |_, ()| Task::none());
    let work = app.start_work();
    drop(app.update(Message::TrayToggle));
    assert!(app.window_id.is_some() && app.unsubmitted_checked_at.is_none());
    drop(app.update(messages(work).await.remove(0)));
    assert!(app.unsubmitted_checked_at.is_some());
}

#[tokio::test]
async fn a_limit_that_ran_out_during_the_copy_counts_once_the_token_is_read() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut app, unlock, change) = changing_account(old.path(), new.path());
    let _entry = app.before_leaving(Change::Entry, Task::none());
    drop(app.update(Message::QuitApp));
    let limit = Message::Leaving(LeavingMsg::TookTooLong(1));
    assert!(!messages_and_exit(app.update(limit)).await.1);
    let changed = messages(change).await.remove(0);
    let token = app.update(changed);
    // The end was asked for before this answer, which only ends the task.
    unlock.send(()).unwrap();
    assert!(messages_and_exit(token).await.1);
}

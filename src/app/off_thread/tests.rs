use std::sync::mpsc::{Receiver, Sender, channel};

use super::*;
use crate::app::harvest_stub::{NOBODY, connected, messages, run};
use crate::app::{NavMsg, Page, SettingsMsg};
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
    // What the user does meanwhile comes after it, in its order.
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
        app.off_thread(|| panic!("the cake is a lie"), |_, ()| Task::none());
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

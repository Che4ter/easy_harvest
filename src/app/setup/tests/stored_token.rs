//! The credential store is asked off the thread of the window.

use super::*;
use crate::app::harvest_stub::messages;

/// The page right after "Continue" with a stored token, before Harvest answers.
#[tokio::test]
async fn the_page_after_the_folder_stays_while_the_stored_token_is_read() {
    let computer = Computer::new().connected();
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("data");
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    let typed = SettingsMsg::DataDirChanged(dir.display().to_string());
    run(&mut app, Message::Settings(typed)).await;
    let look = app.update(Message::Setup(SetupMsg::Next));
    let mut steps = Vec::new();
    for message in messages(look).await {
        drop(app.update(message));
        steps.push((app.setup.step, app.connect.connecting));
    }
    assert_eq!(
        steps.last(),
        Some(&(Some(SetupStep::Work), true)),
        "{steps:?}"
    );
}

/// Counts the reads of the credential store.
struct Counting(MemoryStore, std::sync::atomic::AtomicUsize);
impl easy_harvest_store::token::CredentialStore for Counting {
    fn get(&self) -> keyring::Result<ApiToken> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.0.get()
    }
    fn set(&self, token: &ApiToken) -> keyring::Result<()> {
        self.0.set(token)
    }
    fn delete(&self) -> keyring::Result<()> {
        self.0.delete()
    }
}

/// Connected in the setup, then back to a folder with the settings of another account.
#[tokio::test]
async fn the_token_for_the_account_of_the_folder_is_read_once() {
    let computer = Computer::with(
        vec![accounts(&[SCIENCE, MESA])],
        vec![tasks(&[(7, "Vacation")])],
    )
    .connected();
    let root = tempfile::tempdir().unwrap();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    app.client = Some(client(&computer.url));
    let second = root.path().join("second");
    let mut found = Settings::new(second.clone());
    found.account_id = MESA.0.to_string();
    settings_file::save(&found).unwrap();
    let counting = Arc::new(Counting(MemoryStore::with_token(TOKEN), 0.into()));
    app.off_thread.credentials = Arc::<Counting>::clone(&counting);
    choose(&mut app, &second).await;
    assert_eq!(counting.1.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// The setup ends with an update that waits, while the credential store is still asked.
#[tokio::test]
async fn no_update_is_installed_while_the_token_is_read() {
    let computer = Computer::new();
    let root = tempfile::tempdir().unwrap();
    let mut app = computer.at_work(&root.path().join("data")).await;
    download(&mut app);
    app.off_thread.is_real = true;
    app.setup.task = TaskChoice::NotInTheList;
    for msg in [
        SetupMsg::FitsMe,
        SetupMsg::Since(Since::ThisYear),
        SetupMsg::StartDayChanged("01.12.2026".into()),
        SetupMsg::Next,
    ] {
        send(&mut app, msg).await;
    }
    drop(app.update(Message::Setup(SetupMsg::Finish)));
    assert!(
        !app.is_setup_open(),
        "{:?} {:?}",
        app.setup,
        app.setup.error
    );
    assert!(
        !matches!(app.update_state, crate::app::UpdateState::Installing { .. }),
        "installs while {:?}",
        app.off_thread
    );
}

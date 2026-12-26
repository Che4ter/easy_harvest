//! A change that fails while a version is loaded: only the banner says so, and the restart would
//! take that away.

use super::*;

/// The press on "Update now"; the download runs until [`downloaded`].
async fn press_update_now(app: &mut EasyHarvest) {
    let tag = "v1.13.0".into();
    let assets = Some(version());
    app.update_state = UpdateState::Available { tag, assets };
    click(app, "Update now").await;
    assert!(matches!(app.update_state, UpdateState::Downloading { .. }));
}

/// Harvest refuses the entry `number`, whose form went away with a change of the page.
fn refuse_entry(app: &mut EasyHarvest, number: u64) {
    let refused = SaveError::Refused("The project is archived.".into());
    let request = SaveRequest {
        number,
        ..request()
    };
    send(app, entry_msg(EntryMsg::Created(request, Err(refused))));
    send(app, finished(Change::Entry));
}

/// A press on "Update now", and an entry that fails while the version is loaded; only the banner
/// says so.
async fn failed_while_downloading(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    press_update_now(&mut app).await;
    let _saving = save(&mut app);
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Vacation)));
    refuse_entry(&mut app, 1);
    app
}

async fn assert_left_to_the_user(app: &mut EasyHarvest) {
    send(app, Message::WorkDay(WorkDayMsg::Tick));
    assert!(!app.is_installing());
    let texts = shown(app).await;
    for part in ["The project is archived.", "The update is ready."] {
        assert!(texts.iter().any(|text| text.contains(part)), "{texts:?}");
    }
    click(app, "Restart now").await;
    assert!(app.is_installing());
}

#[tokio::test]
async fn a_failure_while_the_update_is_loaded_leaves_the_restart_to_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = failed_while_downloading(dir.path()).await;
    send(&mut app, downloaded());
    assert_left_to_the_user(&mut app).await;
}

#[tokio::test]
async fn a_failure_while_the_update_is_loaded_outlives_another_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = failed_while_downloading(dir.path()).await;
    send(&mut app, Message::Vacation(VacationMsg::ShowForm));
    send(&mut app, downloaded());
    send(&mut app, Message::Vacation(VacationMsg::HideForm));
    assert_left_to_the_user(&mut app).await;
}

/// Nothing waits for a change of one request, but its failure is in the banner only as well.
#[tokio::test]
async fn a_failed_deletion_or_timer_leaves_the_restart_to_the_user() {
    let archived = || "The project is archived.".to_owned();
    let refused = || Err(SaveError::Refused(archived()));
    for failed in [
        entry_msg(EntryMsg::Deleted(1, refused())),
        Message::Vacation(VacationMsg::EntryDeleted(1, refused())),
        entry_msg(EntryMsg::TimerStarted(
            1,
            Err(SaveError::Refused(archived())),
        )),
        entry_msg(EntryMsg::TimerStopped(
            1,
            Err(SaveError::Refused(archived())),
        )),
    ] {
        for is_account_left in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = connected(dir.path(), NOBODY);
            press_update_now(&mut app).await;
            if is_account_left {
                app.on_answer_of_left_account(0, &failed);
            } else {
                send(&mut app, failed.clone());
            }
            send(&mut app, downloaded());
            assert_left_to_the_user(&mut app).await;
        }
    }
}

#[tokio::test]
async fn a_deletion_that_works_does_not_hold_the_update() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    press_update_now(&mut app).await;
    send(&mut app, entry_msg(EntryMsg::Deleted(1, Ok(()))));
    send(&mut app, downloaded());
    assert!(app.is_installing());
}

/// The form of the second failure says it itself, but the banner still says the first.
#[tokio::test]
async fn a_failure_in_a_form_does_not_make_one_in_the_banner_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = failed_while_downloading(dir.path()).await;
    let _saving = save(&mut app);
    let number = app.entry_form.as_ref().unwrap().request;
    refuse_entry(&mut app, number);
    send(&mut app, downloaded());
    send(&mut app, entry_msg(EntryMsg::CancelForm));
    assert_left_to_the_user(&mut app).await;
}

/// Who presses "Update now" has the failure of before in sight.
#[tokio::test]
async fn an_update_started_after_a_failure_restarts_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = failed_while_downloading(dir.path()).await;
    press_update_now(&mut app).await;
    send(&mut app, downloaded());
    assert!(app.is_installing());
}

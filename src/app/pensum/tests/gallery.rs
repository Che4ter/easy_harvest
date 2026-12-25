//! The lists with an open question and the forms of the pensum for `scripts/gallery.sh`.

use super::delete_question::{ask, lists, opened};
use super::unusable::break_history;
use super::*;
use crate::app::gallery::{folder, save, save_after};

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_lists() {
    for list in lists() {
        let name = list.name.replace(' ', "-");
        let dir = folder(&name);
        let old = old_folder();
        for file in ["settings.json", "team_settings.json"] {
            std::fs::copy(old.path().join(file), dir.path().join(file)).unwrap();
        }
        let mut app = opened(dir.path(), &list);
        save(&app, &format!("list-{name}")).await;
        ask(&mut app, &list, 0);
        save(&app, &format!("list-{name}-delete")).await;
        if list.name == "own carryovers" {
            let form = [
                PensumMsg::AddOpen(Person::Own),
                PensumMsg::DateChanged("soon".into()),
                PensumMsg::PercentageChanged("80".into()),
                PensumMsg::Save,
            ];
            save_after(&mut app, "pensum-form-wrong", form.map(Message::Pensum)).await;
        }
        if list.name == "extra vacation days" {
            let form = [
                ExtraVacationMsg::Open(Person::Own),
                ExtraVacationMsg::DaysChanged("cake".into()),
                ExtraVacationMsg::Save,
            ];
            let form = form.map(Message::ExtraVacation);
            save_after(&mut app, "extra-vacation-form-wrong", form).await;
        }
    }
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_history() {
    let dir = folder("history");
    let old = old_folder();
    for file in ["settings.json", "team_settings.json"] {
        std::fs::copy(old.path().join(file), dir.path().join(file)).unwrap();
    }
    drop(started(dir.path()));
    // As if an older version had changed it.
    edit(dir.path(), "settings.json", |file| {
        file["work_percentage"] = 0.6.into();
    });
    let mut app = started(dir.path());
    app.page = Page::Settings;
    save(&app, "pensum-changed-outside").await;

    break_history(dir.path(), "missing");
    let mut app = started(dir.path());
    app.page = Page::Settings;
    save(&app, "history-missing").await;
    let ask = PensumMsg::DeleteAsk(Person::Own, ListEntry::MissingHistory);
    save_after(&mut app, "history-missing-ask", [Message::Pensum(ask)]).await;
}

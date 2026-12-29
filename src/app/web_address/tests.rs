use crate::app::drawn::shown;
use crate::app::{EasyHarvest, Message, Page, SettingsMsg, UnsubmittedMsg};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_harvest::client::HarvestClient;

const REFUSED: &str = "Enter the address like yourcompany.harvestapp.com.";
const STORED: &str = "https://aperture.harvestapp.com";

/// A connected app that shows the settings and knows an address.
fn settings_page(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.page = Page::Settings;
    app.client = HarvestClient::for_stub(&ApiToken::new("t"), "1", "http://127.0.0.1:9").ok();
    app.settings.harvest_web_address = Some(STORED.into());
    app
}

fn save(app: &mut EasyHarvest, text: &str) {
    for msg in [
        SettingsMsg::WebAddressChanged(text.into()),
        SettingsMsg::SaveWebAddress,
    ] {
        drop(app.update(Message::Settings(msg)));
    }
}

#[tokio::test]
async fn an_address_that_is_no_harvest_site_is_refused_and_the_stored_one_stays() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = settings_page(dir.path());
    for text in ["acme corp", "http://"] {
        save(&mut app, text);
        assert_eq!(app.settings.harvest_web_address.as_deref(), Some(STORED));
        assert_eq!(app.settings_form.web_address_input, text);
        assert!(shown(&app).await.iter().any(|text| text == REFUSED));
    }
    save(&mut app, "acme");
    let site = "https://acme.harvestapp.com";
    assert_eq!(app.settings.harvest_web_address.as_deref(), Some(site));
    assert_eq!(app.settings_form.web_address_input, site);
    assert!(!shown(&app).await.iter().any(|text| text == REFUSED));

    save(&mut app, " ");
    assert_eq!(app.settings.harvest_web_address, None);
}

/// Harvest's answer to the look-up of the address may arrive while the user types one.
#[test]
fn the_address_harvest_names_leaves_what_is_typed() {
    let found = "https://aperture.harvestapp.com";
    for (typed, shown) in [("", found), ("blackmesa.harv", "blackmesa.harv")] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = settings_page(dir.path());
        app.settings.harvest_web_address = None;
        let typing = SettingsMsg::WebAddressChanged(typed.into());
        drop(app.update(Message::Settings(typing)));

        let answer = UnsubmittedMsg::CompanyLoaded(Ok(found.into()));
        drop(app.update(Message::Unsubmitted(answer)));

        assert_eq!(app.settings.harvest_web_address.as_deref(), Some(found));
        assert_eq!(app.settings_form.web_address_input, shown);
        assert_eq!(app.is_web_address_typed(), !typed.is_empty());
    }
}

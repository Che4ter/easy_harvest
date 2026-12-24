//! The page for `scripts/gallery.sh`.

use super::*;
use crate::app::gallery::{folder, save};

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_bookings() {
    let dir = folder("bookings");
    let (mut app, _) = connected_page(dir.path());
    save(&app, "bookings-no-project").await;
    act(&mut app, BookingsMsg::ProjectQueryChanged("e".into())).await;
    save(&app, "bookings-search").await;
    for project in [CHAMBER, CENTER] {
        act(&mut app, BookingsMsg::ProjectChosen(project)).await;
    }
    save(&app, "bookings").await;
    act(&mut app, BookingsMsg::OnlyWithoutNote(true)).await;
    save(&app, "bookings-without-note").await;
    act(&mut app, BookingsMsg::OnlyWithoutNote(false)).await;
    act(&mut app, BookingsMsg::PeriodChosen(Period::FromTo)).await;
    act(&mut app, BookingsMsg::FromChanged("soon".into())).await;
    save(&app, "bookings-wrong-date").await;
}

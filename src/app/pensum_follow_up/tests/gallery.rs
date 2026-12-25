//! What is found after a change of the pensum, for `scripts/gallery.sh`.

use super::*;
use crate::app::gallery::{folder, save};

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_follow_up() {
    let dir = folder("follow-up");
    let mut bookings = a_year();
    bookings.push(held(50, "2025-03-04", 4.1));
    let (url, ..) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "50").await;
    app.page = Page::Settings;
    save(&app, "pensum-follow-up").await;
}

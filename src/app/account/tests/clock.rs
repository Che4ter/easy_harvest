//! The clock is set back while Harvest is not reachable, as after a start with another system.

use super::*;
use crate::app::harvest_stub::{NOBODY, connected, run};
use crate::app::{Clock, WorkDayMsg};

/// Noon on 15 January 2025, when the app starts.
const START: i64 = 1_736_942_400;

/// The clock ticks `seconds` after the start; whether `kind` is asked for then.
fn asks(app: &mut EasyHarvest, seconds: i64, kind: AccountRequest) -> bool {
    app.clock = Clock::Fixed(Timestamp::from_unix_seconds(START + seconds).unwrap());
    send(app, Message::WorkDay(WorkDayMsg::Tick));
    app.is_running(kind)
}

#[tokio::test]
async fn a_failed_request_is_sent_again_soon_after_the_clock_was_set_back() {
    let day = Message::Nav(NavMsg::PageChanged(Page::Day));
    for (kind, user, first) in [
        (AccountRequest::User, None, Message::LoadProfile),
        (AccountRequest::Day, Some(1), day),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.harvest_user_id = user;
        run(&mut app, first.clone()).await;
        assert!(!asks(&mut app, 59, kind), "{kind:?}");

        assert!(asks(&mut app, -7200, kind), "{kind:?}");
        app.account_requests.reads.stop(kind);
        assert!(!asks(&mut app, -7200 + 59, kind), "{kind:?} at every tick");
        assert!(asks(&mut app, -7200 + 60, kind), "{kind:?}");
    }
}

//! What counts while the page about the data folder is shown. Like
//! [`read_only`](super::super::read_only), every message says which kind it is: a new one does not
//! compile until it does.

use crate::app::{Message, PensumMsg, SchemaMsg, WorkDayMsg};

impl Message {
    /// Whether it is handled as always: the window, the tray, the end of the app, the update, and
    /// the answers of Harvest to what was asked before. What the user does on a page that is not
    /// shown does not count.
    pub(super) const fn is_for_schema_page(&self) -> bool {
        match self {
            Self::Pensum(msg) => msg.is_answer(),
            Self::TrayToggle
            | Self::TrayReady
            | Self::TrayUnavailable
            | Self::TrayHidden
            | Self::TrayMenuRefreshed
            | Self::QuitApp
            | Self::Ignored
            | Self::WorkDone(_)
            | Self::Leaving(_)
            | Self::Schema(_)
            | Self::WindowRescaled(_)
            | Self::WindowSizeRestore(..)
            | Self::WindowCloseRequested(_)
            | Self::Answer(..)
            | Self::OfAccount(..)
            | Self::PastYears(_)
            | Self::UpdateCheckResult(..)
            | Self::OpenReleases
            | Self::StartUpdate
            | Self::UpdateDownloaded(_)
            | Self::UpdateInstalled(_)
            | Self::WindowDrawn
            | Self::TabPressed { .. } => true,
            Self::Nav(_)
            | Self::Entry(_)
            | Self::WorkDay(_)
            | Self::Settings(_)
            | Self::Connect(_)
            | Self::Setup(_)
            | Self::Stats(_)
            | Self::Adjustment(..)
            | Self::Vacation(_)
            | Self::Billable(_)
            | Self::ProjectTracking(_)
            | Self::Bookings(_)
            | Self::Team(_)
            | Self::ExtraVacation(_)
            | Self::Unsubmitted(_)
            | Self::LoadProfile
            | Self::CurrentUserLoaded(_)
            | Self::NoticeClosed(_)
            | Self::TestVersionsToggled(_) => false,
        }
    }
}

impl SchemaMsg {
    /// Whether it is an answer to a damaged number, which the first page of the setup asks for too.
    pub(in crate::app) const fn is_for_setup(&self) -> bool {
        match self {
            Self::TryAgain | Self::AskToUse | Self::CancelUse | Self::Use => true,
            Self::Looked(_) | Self::OpenReleases | Self::ChooseFolder => false,
        }
    }
}

impl PensumMsg {
    /// Whether Harvest has answered: a correction of bookings goes on to its end.
    const fn is_answer(&self) -> bool {
        match self {
            Self::BookingsRead(..) | Self::CorrectionStep(..) => true,
            Self::AddOpen(_)
            | Self::EditOpen(..)
            | Self::DateChanged(_)
            | Self::PercentageChanged(_)
            | Self::Save
            | Self::Cancel
            | Self::DeleteAsk(..)
            | Self::DeleteCancel
            | Self::Delete(..)
            | Self::TryAgain
            | Self::StartNew
            | Self::IgnoreOutside(_)
            | Self::ReadBookingsAgain(_)
            | Self::CorrectBookings(_)
            | Self::CloseFollowUp(_) => false,
        }
    }
}

impl WorkDayMsg {
    /// Whether the menu of the tray icon has it.
    pub(super) const fn is_in_tray_menu(&self) -> bool {
        match self {
            Self::Start | Self::StartBreak | Self::EndBreak | Self::End | Self::Resume => true,
            Self::Tick
            | Self::EditStart
            | Self::EditCancel
            | Self::StartInputChanged(_)
            | Self::EndInputChanged(_)
            | Self::BreakStartChanged(..)
            | Self::BreakEndChanged(..)
            | Self::BreakDelete(_)
            | Self::BreakAdd
            | Self::EditSave => false,
        }
    }
}

//! What the user cannot do while the pages show a member of the team. Every page asks here, once
//! and before its handler: a new message does not compile until it says which kind it is.

use super::{EntryMsg, ListEntry, Message, PensumMsg, Person, VacationMsg};

#[cfg(test)]
mod tests;

impl Message {
    /// Whether the user changes their own bookings or adjustments with it, or types something for
    /// that, on a page that shows the data of a member meanwhile.
    ///
    /// Never an answer from Harvest: it tells what has happened to the user's own data, whoever is
    /// shown. The settings, the team and the work day in the tray are the user's at any time. The
    /// lead changes the adjustments and the extra vacation days of members too: an adjustment says
    /// whose it is, the extra days ask themselves.
    pub(super) fn is_from_user(&self) -> bool {
        match self {
            Self::Entry(msg) => msg.is_from_user(),
            Self::Vacation(msg) => msg.is_from_user(),
            Self::Pensum(msg) => msg.is_from_user(),
            Self::Adjustment(who, _) => *who == Person::Own,
            Self::Nav(_)
            | Self::TrayToggle
            | Self::TrayReady
            | Self::TrayUnavailable
            | Self::TrayHidden
            | Self::TrayMenuRefreshed
            | Self::QuitApp
            | Self::Ignored
            | Self::WorkDone(_)
            | Self::Leaving(_)
            | Self::WorkDay(_)
            | Self::Settings(_)
            | Self::Connect(_)
            | Self::Setup(_)
            | Self::Billable(_)
            | Self::ProjectTracking(_)
            | Self::Bookings(_)
            | Self::Stats(_)
            | Self::Team(_)
            | Self::ExtraVacation(_)
            | Self::CarryoverComputed(..)
            | Self::Unsubmitted(_)
            | Self::WindowIdReceived(_)
            | Self::WindowRescaled(_)
            | Self::WindowSizeRestore(..)
            | Self::WindowCloseRequested(_)
            | Self::LoadProfile
            | Self::CurrentUserLoaded(_)
            | Self::Answer(..)
            | Self::OfAccount(..)
            | Self::UpdateCheckResult(..)
            | Self::TestVersionsToggled(_)
            | Self::NoticeClosed(_)
            | Self::OpenReleases
            | Self::StartUpdate
            | Self::UpdateDownloaded(_)
            | Self::UpdateInstalled(_)
            | Self::WindowDrawn
            | Self::TabPressed { .. } => false,
        }
    }
}

impl EntryMsg {
    const fn is_from_user(&self) -> bool {
        match self {
            Self::ShowForm
            | Self::Edit(_)
            | Self::CancelForm
            | Self::ProjectQueryChanged(_)
            | Self::ProjectSelected(_)
            | Self::HoursChanged(_)
            | Self::NotesChanged(_)
            | Self::FocusHours
            | Self::FocusNotes
            | Self::Submit
            | Self::StartTimer
            | Self::Delete(_)
            | Self::TimerStart(_)
            | Self::TimerStop(_)
            | Self::TemplateApply(_)
            | Self::FillRemaining => true,
            Self::Loaded(_)
            | Self::RunningLoaded(_)
            | Self::AssignmentsLoaded(_)
            // The settings page asks for the tasks with it, and nothing is changed.
            | Self::SyncAssignments
            | Self::Created(..)
            | Self::Updated(..)
            | Self::Deleted(..)
            | Self::TimerStarted(..)
            | Self::TimerStopped(..) => false,
        }
    }
}

impl VacationMsg {
    const fn is_from_user(&self) -> bool {
        match self {
            Self::ShowForm
            | Self::HideForm
            | Self::FromChanged(_)
            | Self::ToChanged(_)
            | Self::DayTypeFull
            | Self::DayTypeHalf
            | Self::TaskSelected(_)
            | Self::FormSubmit
            | Self::DeleteEntry(_) => true,
            Self::Refresh
            | Self::YearPrev
            | Self::YearNext
            | Self::EntriesLoaded(_)
            | Self::ChooseTask
            | Self::EntriesCreated(_)
            | Self::EntryDeleted(..) => false,
        }
    }
}

impl PensumMsg {
    const fn is_from_user(&self) -> bool {
        match self {
            // The day page shows the bookings of the viewed member too.
            Self::CorrectBookings(_) | Self::DeleteAsk(_, ListEntry::DayEntry(_)) => true,
            // The settings page, which shows no member.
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
            | Self::BookingsRead(..)
            | Self::ReadBookingsAgain(_)
            | Self::CorrectionStep(..)
            | Self::CloseFollowUp(_) => false,
        }
    }
}

//! What counts while the setup is open. Like [`read_only`](super::super::read_only), every message
//! says which kind it is: a new one does not compile until it does.

use crate::app::{EntryMsg, Message, PensumMsg, SettingsMsg, UnsubmittedMsg};

impl Message {
    /// Whether it counts while the setup is open. What does not belongs to a page that is not
    /// shown, to the work day in the tray menu, or is a late answer for one of them.
    pub(in crate::app) fn is_for_setup(&self) -> bool {
        match self {
            Self::Entry(msg) => msg.is_for_setup(),
            Self::Settings(msg) => msg.is_for_setup(),
            Self::Pensum(msg) => msg.is_for_setup(),
            Self::Unsubmitted(msg) => msg.is_for_setup(),
            Self::Schema(msg) => msg.is_for_setup(),
            Self::TrayToggle
            | Self::TrayReady
            | Self::TrayUnavailable
            | Self::TrayHidden
            | Self::TrayMenuRefreshed
            | Self::QuitApp
            | Self::Ignored
            | Self::WorkDone(_)
            | Self::Leaving(_)
            | Self::Connect(_)
            | Self::Setup(_)
            | Self::WindowRescaled(_)
            | Self::WindowSizeRestore(..)
            | Self::WindowCloseRequested(_)
            | Self::LoadProfile
            | Self::CurrentUserLoaded(_)
            | Self::Answer(..)
            | Self::OfAccount(..)
            | Self::UpdateCheckResult(..)
            | Self::NoticeClosed(_)
            | Self::OpenReleases
            | Self::StartUpdate
            | Self::UpdateDownloaded(_)
            | Self::UpdateInstalled(_)
            | Self::WindowDrawn
            | Self::TabPressed { .. } => true,
            Self::Nav(_)
            | Self::WorkDay(_)
            | Self::Stats(_)
            | Self::Adjustment(..)
            | Self::Vacation(_)
            | Self::Billable(_)
            | Self::ProjectTracking(_)
            | Self::Bookings(_)
            | Self::Team(_)
            | Self::ExtraVacation(_)
            | Self::PastYears(_)
            | Self::TestVersionsToggled(_) => false,
        }
    }
}

impl EntryMsg {
    const fn is_for_setup(&self) -> bool {
        match self {
            Self::AssignmentsLoaded(_) => true,
            Self::Loaded(_)
            | Self::RunningLoaded(_)
            | Self::SyncAssignments
            | Self::ShowForm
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
            | Self::Created(..)
            | Self::Updated(..)
            | Self::Delete(_)
            | Self::Deleted(..)
            | Self::TimerStart(_)
            | Self::TimerStop(_)
            | Self::TimerStarted(..)
            | Self::TimerStopped(..)
            | Self::TemplateApply(_)
            | Self::FillRemaining => false,
        }
    }
}

impl SettingsMsg {
    const fn is_for_setup(&self) -> bool {
        match self {
            Self::DataDirChanged(_) | Self::PickDataDir | Self::DataDirPicked(_) => true,
            Self::Disconnect
            | Self::WeeklyHoursChanged(_)
            | Self::HolidaysChanged(_)
            | Self::FirstWorkDayChanged(_)
            | Self::SaveProfile
            | Self::CarryoverYearChanged(_)
            | Self::CarryoverHolidayChanged(_)
            | Self::CarryoverOvertimeChanged(_)
            | Self::CarryoverSave
            | Self::CarryoverEdit(_)
            | Self::CarryoverDelete(_)
            | Self::HolidayTaskToggle(_)
            | Self::HolidayTaskQueryChanged(_)
            | Self::SaveDataDir
            | Self::AutostartToggle
            | Self::HolidayViewYearPrev
            | Self::HolidayViewYearNext
            | Self::TemplateAddOpen
            | Self::TemplateAddCancel
            | Self::TemplateAddLabelChanged(_)
            | Self::TemplateAddProjectQueryChanged(_)
            | Self::TemplateAddProjectSelected(_)
            | Self::TemplateAddHoursChanged(_)
            | Self::TemplateAddNotesChanged(_)
            | Self::TemplateAddSave
            | Self::TemplateDelete(_)
            | Self::TemplateMoveUp(_)
            | Self::TemplateMoveDown(_)
            | Self::CarryoverReset
            | Self::TeamLeadModeToggle
            | Self::DismissAdminHint
            | Self::WebAddressChanged(_)
            | Self::SaveWebAddress => false,
        }
    }
}

impl PensumMsg {
    const fn is_for_setup(&self) -> bool {
        match self {
            Self::TryAgain | Self::StartNew => true,
            Self::AddOpen(_)
            | Self::EditOpen(..)
            | Self::DateChanged(_)
            | Self::PercentageChanged(_)
            | Self::Save
            | Self::Cancel
            | Self::DeleteAsk(..)
            | Self::DeleteCancel
            | Self::Delete(..)
            | Self::IgnoreOutside(_)
            | Self::BookingsRead(..)
            | Self::ReadBookingsAgain(_)
            | Self::CorrectBookings(_)
            | Self::CorrectionStep(..)
            | Self::CloseFollowUp(_) => false,
        }
    }
}

impl UnsubmittedMsg {
    const fn is_for_setup(&self) -> bool {
        match self {
            Self::CompanyLoaded(_) => true,
            Self::Check { .. } | Self::Loaded(_) | Self::OpenInHarvest | Self::Dismiss => false,
        }
    }
}

use crate::app::banner::Notice;
use crate::app::entry_save::SaveRequest;
use crate::app::harvest_stub::{NOBODY, connected, entry, entry_msg};
use crate::app::tests::team_member;
use crate::app::{
    AccountRequest, BillableMsg, BookingsMsg, ConnectMsg, CorrectionStep, EasyHarvest, EntryMsg,
    ExtraVacationMsg, Group, LeavingMsg, ListEntry, Message, NavMsg, PensumMsg, PensumRow, Person,
    ProjectTrackingMsg, SaveError, SettingsMsg, SetupMsg, StatsMsg, TeamMsg, UnsubmittedMsg,
    UpdateCheck, VacationMsg, WorkDayMsg, YearError,
};
use easy_harvest_core::time::Date;
use easy_harvest_update::installer::InstallError;
use easy_harvest_update::release::Channel;
use std::path::Path;

const OWN: Person = Person::Own;

/// Every message of a type with whether it is held back. A new one does not compile here until it
/// stands in one of the two lists.
macro_rules! table {
    ($type:ident: held { $($held:pat => $h:expr,)* } passes { $($passes:pat => $p:expr,)* }) => {{
        fn is_held(message: &$type) -> bool {
            match message {
                $($held => true,)*
                $($passes => false,)*
            }
        }
        for message in [$($h,)* $($p,)*] {
            assert_eq!(message.is_from_user(), is_held(&message), "{message:?}");
        }
        (vec![$($h,)*], vec![$($p,)*])
    }};
}

fn text() -> String {
    "Cake".into()
}

fn day() -> Date {
    Date::new(2025, 1, 15).unwrap()
}

fn with_chell(dir: &Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.team_settings.members.push(team_member(9, "Chell"));
    app
}

fn request() -> SaveRequest {
    SaveRequest {
        number: 1,
        date: day(),
    }
}

fn refused() -> SaveError {
    SaveError::Refused(text())
}

fn entries() -> (Vec<EntryMsg>, Vec<EntryMsg>) {
    table!(EntryMsg:
        held {
            EntryMsg::ShowForm => EntryMsg::ShowForm,
            EntryMsg::Edit(_) => EntryMsg::Edit(1),
            EntryMsg::CancelForm => EntryMsg::CancelForm,
            EntryMsg::ProjectQueryChanged(_) => EntryMsg::ProjectQueryChanged(text()),
            EntryMsg::ProjectSelected(_) => EntryMsg::ProjectSelected(0),
            EntryMsg::HoursChanged(_) => EntryMsg::HoursChanged("1:30".into()),
            EntryMsg::NotesChanged(_) => EntryMsg::NotesChanged(text()),
            EntryMsg::FocusHours => EntryMsg::FocusHours,
            EntryMsg::FocusNotes => EntryMsg::FocusNotes,
            EntryMsg::Submit => EntryMsg::Submit,
            EntryMsg::StartTimer => EntryMsg::StartTimer,
            EntryMsg::DeleteRequest(_) => EntryMsg::DeleteRequest(1),
            EntryMsg::DeleteCancel => EntryMsg::DeleteCancel,
            EntryMsg::Delete(_) => EntryMsg::Delete(1),
            EntryMsg::TimerStart(_) => EntryMsg::TimerStart(1),
            EntryMsg::TimerStop(_) => EntryMsg::TimerStop(1),
            EntryMsg::TemplateApply(_) => EntryMsg::TemplateApply(0),
            EntryMsg::FillRemaining => EntryMsg::FillRemaining,
        }
        passes {
            EntryMsg::Loaded(_) => EntryMsg::Loaded(Err(text())),
            EntryMsg::RunningLoaded(_) => EntryMsg::RunningLoaded(Ok(None)),
            EntryMsg::AssignmentsLoaded(_) => EntryMsg::AssignmentsLoaded(Err(text())),
            EntryMsg::SyncAssignments => EntryMsg::SyncAssignments,
            EntryMsg::Created(..) => EntryMsg::Created(request(), Err(refused())),
            EntryMsg::Updated(..) => EntryMsg::Updated(request(), Err(refused())),
            EntryMsg::Deleted(..) => EntryMsg::Deleted(1, Err(refused())),
            EntryMsg::TimerStarted(..) => EntryMsg::TimerStarted(1, Err(text())),
            EntryMsg::TimerStopped(..) => EntryMsg::TimerStopped(1, Err(text())),
        }
    )
}

fn vacation() -> (Vec<VacationMsg>, Vec<VacationMsg>) {
    table!(VacationMsg:
        held {
            VacationMsg::ShowForm => VacationMsg::ShowForm,
            VacationMsg::HideForm => VacationMsg::HideForm,
            VacationMsg::FromChanged(_) => VacationMsg::FromChanged(text()),
            VacationMsg::ToChanged(_) => VacationMsg::ToChanged(text()),
            VacationMsg::DayTypeFull => VacationMsg::DayTypeFull,
            VacationMsg::DayTypeHalf => VacationMsg::DayTypeHalf,
            VacationMsg::TaskSelected(_) => VacationMsg::TaskSelected(1),
            VacationMsg::FormSubmit => VacationMsg::FormSubmit,
            VacationMsg::DeleteEntry(_) => VacationMsg::DeleteEntry(1),
        }
        passes {
            VacationMsg::Refresh => VacationMsg::Refresh,
            VacationMsg::YearPrev => VacationMsg::YearPrev,
            VacationMsg::YearNext => VacationMsg::YearNext,
            VacationMsg::EntriesLoaded(_) => VacationMsg::EntriesLoaded(Err(text())),
            VacationMsg::ChooseTask => VacationMsg::ChooseTask,
            VacationMsg::EntriesCreated(_) => VacationMsg::EntriesCreated(Ok(Vec::new())),
            VacationMsg::EntryDeleted(..) => VacationMsg::EntryDeleted(1, Err(refused())),
        }
    )
}

fn stats() -> (Vec<StatsMsg>, Vec<StatsMsg>) {
    table!(StatsMsg:
        held {
            StatsMsg::ShowAdjForm => StatsMsg::ShowAdjForm,
            StatsMsg::HideAdjForm => StatsMsg::HideAdjForm,
            StatsMsg::AdjDateChanged(_) => StatsMsg::AdjDateChanged(text()),
            StatsMsg::AdjHoursChanged(_) => StatsMsg::AdjHoursChanged(text()),
            StatsMsg::AdjReasonChanged(_) => StatsMsg::AdjReasonChanged(text()),
            StatsMsg::AdjSubmit => StatsMsg::AdjSubmit,
            StatsMsg::AdjDelete(_) => StatsMsg::AdjDelete(1),
        }
        passes {
            StatsMsg::Refresh => StatsMsg::Refresh,
            StatsMsg::YearPrev => StatsMsg::YearPrev,
            StatsMsg::YearNext => StatsMsg::YearNext,
            StatsMsg::Loaded(_) => StatsMsg::Loaded(Err(YearError::Load(text()))),
        }
    )
}

fn pensum() -> (Vec<PensumMsg>, Vec<PensumMsg>) {
    table!(PensumMsg:
        held {
            PensumMsg::CorrectBookings(_) => PensumMsg::CorrectBookings(Group::Sure),
        }
        passes {
            PensumMsg::AddOpen(_) => PensumMsg::AddOpen(OWN),
            PensumMsg::EditOpen(..) => PensumMsg::EditOpen(OWN, PensumRow::Start),
            PensumMsg::DateChanged(_) => PensumMsg::DateChanged(text()),
            PensumMsg::PercentageChanged(_) => PensumMsg::PercentageChanged(text()),
            PensumMsg::Save => PensumMsg::Save,
            PensumMsg::Cancel => PensumMsg::Cancel,
            PensumMsg::DeleteAsk(..) => PensumMsg::DeleteAsk(OWN, ListEntry::Adjustment(1)),
            PensumMsg::DeleteCancel => PensumMsg::DeleteCancel,
            PensumMsg::Delete(..) => PensumMsg::Delete(OWN, day()),
            PensumMsg::TryAgain => PensumMsg::TryAgain,
            PensumMsg::StartNew => PensumMsg::StartNew,
            PensumMsg::IgnoreOutside(_) => PensumMsg::IgnoreOutside(OWN),
            PensumMsg::BookingsRead(..) => PensumMsg::BookingsRead(OWN, 1, Err(text())),
            PensumMsg::ReadBookingsAgain(_) => PensumMsg::ReadBookingsAgain(OWN),
            PensumMsg::CorrectionStep(..) => {
                PensumMsg::CorrectionStep(1, CorrectionStep::Read(Err(text())))
            },
            PensumMsg::CloseFollowUp(_) => PensumMsg::CloseFollowUp(OWN),
        }
    )
}

#[test]
fn each_message_of_a_page_with_own_data_is_held_back_or_passes() {
    let (held, passes) = entries();
    let mut messages: Vec<_> = held.into_iter().map(|m| (entry_msg(m), true)).collect();
    messages.extend(passes.into_iter().map(|m| (entry_msg(m), false)));
    let (held, passes) = vacation();
    messages.extend(held.into_iter().map(|m| (Message::Vacation(m), true)));
    messages.extend(passes.into_iter().map(|m| (Message::Vacation(m), false)));
    let (held, passes) = stats();
    messages.extend(held.into_iter().map(|m| (Message::Stats(m), true)));
    messages.extend(passes.into_iter().map(|m| (Message::Stats(m), false)));
    let (held, passes) = pensum();
    messages.extend(held.into_iter().map(|m| (Message::Pensum(m), true)));
    messages.extend(passes.into_iter().map(|m| (Message::Pensum(m), false)));
    for (message, is_held) in messages {
        assert_eq!(message.is_from_user(), is_held, "{message:?}");
        // As the answers arrive.
        let name = format!("{message:?}");
        let answer = Message::Answer(AccountRequest::User, 1, Box::new(message.clone()));
        assert!(!answer.is_from_user(), "{name}");
        assert!(
            !Message::OfAccount(1, Box::new(message)).is_from_user(),
            "{name}"
        );
    }
}

#[test]
fn every_other_message_passes() {
    let id = iced::window::Id::unique();
    let messages = [
        Message::Nav(NavMsg::DateNext),
        Message::TrayToggle,
        Message::TrayReady,
        Message::TrayUnavailable,
        Message::TrayHidden,
        Message::TrayMenuRefreshed,
        Message::QuitApp,
        Message::Leaving(LeavingMsg::TookTooLong(1)),
        Message::WorkDay(WorkDayMsg::Start),
        Message::Settings(SettingsMsg::SaveProfile),
        Message::Connect(ConnectMsg::Submit),
        Message::Setup(SetupMsg::Next),
        Message::Billable(BillableMsg::Refresh),
        Message::ProjectTracking(ProjectTrackingMsg::Refresh),
        Message::Bookings(BookingsMsg::Refresh),
        Message::Team(TeamMsg::AddMember),
        Message::ExtraVacation(ExtraVacationMsg::Save),
        Message::CarryoverComputed(OWN, 1, Err(text())),
        Message::Unsubmitted(UnsubmittedMsg::OpenInHarvest),
        Message::WindowIdReceived(None),
        Message::WindowRescaled(id),
        Message::WindowSizeRestore(id, iced::Size::ZERO),
        Message::WindowCloseRequested(id),
        Message::LoadProfile,
        Message::CurrentUserLoaded(Err(text())),
        Message::UpdateCheckResult(Channel::Stable, UpdateCheck::NoNewer),
        Message::TestVersionsToggled(true),
        Message::NoticeClosed(Notice::Errors),
        Message::OpenReleases,
        Message::StartUpdate,
        Message::UpdateDownloaded(Err(text())),
        Message::UpdateInstalled(Err(InstallError::NotAllowed)),
        Message::WindowDrawn,
        Message::TabPressed { shift: false },
    ];
    for message in messages {
        assert!(!message.is_from_user(), "{message:?}");
    }
}

/// The row has no button to open or answer it while a member is viewed.
#[test]
fn a_question_about_an_own_booking_is_closed_by_the_view_of_a_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_chell(dir.path());
    let tomorrow = app.now.date().add_days(1).unwrap();
    app.vacation.entries = vec![entry(5, &tomorrow.iso(), 8.0, 1, false)];
    let booking = ListEntry::Booking(5);
    drop(app.update(Message::Pensum(PensumMsg::DeleteAsk(OWN, booking))));
    assert!(app.is_asking_to_delete(OWN, booking));
    for msg in [TeamMsg::ImpersonationStart(9), TeamMsg::ImpersonationExit] {
        drop(app.update(Message::Team(msg)));
        assert!(!app.is_asking_to_delete(OWN, booking));
    }
}

/// The booking is not sent from the view of the member, and was sent before the member was opened.
#[test]
fn an_answer_that_arrives_while_a_member_is_viewed_ends_the_own_booking() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_chell(dir.path());
    for msg in [
        EntryMsg::ShowForm,
        EntryMsg::ProjectSelected(0),
        EntryMsg::HoursChanged("1:00".into()),
    ] {
        drop(app.update(entry_msg(msg)));
    }
    app.impersonating = Some(9);
    drop(app.update(entry_msg(EntryMsg::Submit)));
    assert!(!app.entry_form.as_ref().unwrap().submitting);
    app.impersonating = None;
    drop(app.update(entry_msg(EntryMsg::Submit)));
    let form = app.entry_form.as_ref().unwrap();
    assert!(form.submitting);
    let request = SaveRequest {
        number: form.request,
        date: app.current_date,
    };
    app.impersonating = Some(9);
    let answer = EntryMsg::Created(request, Err(refused()));
    drop(app.update(entry_msg(answer)));
    assert!(!app.entry_form.as_ref().unwrap().submitting);
}

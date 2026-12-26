//! The end of the setup: a last look into the data folder, and the first write into it.

use super::{FiguresOf, Preview, SetupReason, SetupStep, TaskChoice, WorkFields};
use crate::app::pensum::{Changer, FactsSaveError};
use crate::app::profile::ProfileSaveError;
use crate::app::{EasyHarvest, Message, Task, ValidatedProfile, report, without_full_stop};
use easy_harvest_core::state::employment::Employment;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_store::{StoreError, employment, schema};

/// Why nothing could be saved in the folder, and what to do. `step` is the page with the button.
fn not_saved_text(e: &StoreError, step: Option<SetupStep>) -> String {
    let reason = plain_reason(e);
    let button = if step == Some(SetupStep::Check) {
        "\"Start\""
    } else {
        "the button"
    };
    format!(
        "Could not save in this folder: {}. Check the folder, then press {button} again.",
        without_full_stop(&reason)
    )
}

/// The reason in plain words, or as the system names it.
fn plain_reason(e: &StoreError) -> String {
    use std::io::ErrorKind::{
        NotFound, PermissionDenied, QuotaExceeded, ReadOnlyFilesystem, StorageFull,
    };
    let (StoreError::Read { source, .. } | StoreError::Write { source, .. }) = e else {
        return match e {
            StoreError::FolderMissing { .. } => GONE.to_owned(),
            _ => e.to_string(),
        };
    };
    match source.kind() {
        PermissionDenied | ReadOnlyFilesystem => "you may not write there".to_owned(),
        StorageFull | QuotaExceeded => "the disk is full".to_owned(),
        NotFound => GONE.to_owned(),
        _ => source.to_string(),
    }
}

/// Said of a folder that is gone when something is saved there.
const GONE: &str = "it is not there any more";

impl EasyHarvest {
    /// Looks into the data folder just before a button goes on or saves, so that nothing comes
    /// between the two. The second value is false when the page has changed or has something to say
    /// first.
    pub(super) fn look_before_going_on(&mut self) -> (Task<Message>, bool) {
        if !self.is_setup_open() {
            return (Task::none(), true);
        }
        if self.is_waiting_for_folder() {
            return (Task::none(), false);
        }
        let step = self.setup.step;
        let look = self.look_into_folder_now();
        if self.setup.error.is_none() && self.setup.step == step {
            self.setup.error = self.setup_folder_problem();
        }
        let goes_on = self.setup.step == step
            && self.setup.reason == SetupReason::First
            && self.setup.error.is_none()
            && self.can_confirm_work();
        (look, goes_on)
    }

    /// Saves everything that was confirmed and opens the day page. After an error the page stays,
    /// with what was there before.
    pub(in crate::app) fn save_setup(&mut self) -> Task<Message> {
        let profile = match self.confirmed_profile() {
            Ok(profile) => profile,
            Err(e) => {
                self.setup.error = Some(e.to_string());
                return Task::none();
            }
        };
        let is_setup = self.is_setup_open();
        if is_setup && !self.write_number_or_say() {
            return Task::none();
        }
        let before = self.settings.clone();
        let first = is_setup.then(|| self.first_facts(&profile));
        // From here on the folder is written.
        let step = self.setup.step.take();
        let saved = match first {
            Some(Ok(known)) => self.store_first_profile(&profile, known),
            Some(Err(e)) => Err(e.into()),
            None => self.save_profile(&profile),
        };
        if let Err(e) = saved {
            // The page goes on asking for what is not saved.
            if is_setup {
                self.settings = before;
            }
            self.setup.step = step;
            self.setup.error = Some(match e.in_folder() {
                Some(e) => not_saved_text(e, step),
                None => format!("Save failed: {e}"),
            });
            return Task::none();
        }
        if is_setup {
            return self.start_with_folder();
        }
        self.setup.work_fields = WorkFields::Closed;
        // They have confirmed them.
        self.set_figures_of(FiguresOf::User);
        self.fill_profile_form();
        self.open_day_page()
    }

    /// Gives the folder the number of this version in place of a lower one, also of a damaged one when
    /// the user has said so. A folder without one gets it with the facts. Returns whether that went
    /// well; else the page says why.
    pub(super) fn write_number_or_say(&mut self) -> bool {
        let dir = &self.settings.data_dir;
        let written = if self.setup.number.is_to_replace(dir) {
            schema::replace_damaged(dir)
        } else {
            schema::raise(dir)
        };
        written.inspect_err(|e| self.say_not_saved(e)).is_ok()
    }

    fn say_not_saved(&mut self, e: &StoreError) {
        report(e);
        self.setup.error = Some(not_saved_text(e, self.setup.step));
    }

    /// The facts of the first setup: what the folder has now, with `profile`.
    ///
    /// # Errors
    ///
    /// As `facts_before_save`.
    fn first_facts(&mut self, profile: &ValidatedProfile) -> Result<Employment, FactsSaveError> {
        self.facts_before_save(Changer::User)?;
        // The line before has said why not, so somebody is known.
        self.facts_with(profile).ok_or(FactsSaveError::NobodyKnown)
    }

    /// Writes the facts, `known`, and the settings into the folder. In one without facts of the user
    /// the settings are first: with them alone the next start imports the same person. Facts that
    /// are there are replaced first, and a copy of them stays.
    ///
    /// # Errors
    ///
    /// What was saved before the error stays, and the next try saves everything again:
    ///
    /// - [`ProfileSaveError::Facts`] when the copy or the facts were not saved.
    /// - [`ProfileSaveError::Settings`] when the settings were not saved.
    fn store_first_profile(
        &mut self,
        profile: &ValidatedProfile,
        known: Employment,
    ) -> Result<(), ProfileSaveError> {
        let today = self.now.date();
        let old_fields = known.clone();
        let into_settings = |settings: &mut Settings| {
            profile.put_into(settings);
            settings.fill_old_fields(&old_fields, today);
        };
        if self.has_no_own_pensum() {
            self.change_settings(Changer::User, into_settings)?;
            let saved = self.save_facts(Changer::User, |facts| facts.own = Some(known));
            if saved.is_err() {
                self.setup.half_saved = easy_harvest_store::settings::read(&self.settings.data_dir)
                    .inspect_err(|e| tracing::warn!(error = %e, "the settings are gone again"))
                    .ok();
            }
            return Ok(saved?);
        }
        self.keep_facts_of_before().map_err(FactsSaveError::from)?;
        self.save_facts(Changer::User, |facts| facts.own = Some(known))?;
        self.change_settings(Changer::User, into_settings)?;
        Ok(())
    }

    /// Makes a copy of the facts that are about to be replaced.
    pub(in crate::app) fn keep_facts_of_before(&self) -> Result<(), StoreError> {
        if let Some(copy) = employment::back_up(&self.settings.data_dir)? {
            tracing::info!(copy = %copy.display(), "kept the facts of before");
        }
        Ok(())
    }

    /// The last button.
    pub(super) fn finish(&mut self) -> Task<Message> {
        if self.setup.reason == SetupReason::SecondComputer {
            return self.finish_on_second_computer();
        }
        if self.setup.step != Some(SetupStep::Check) || !self.can_finish() {
            return Task::none();
        }
        self.setup.error = None;
        let shown = self.preview();
        let arrived = if self.is_setup_open() {
            let (look, goes_on) = self.look_before_going_on();
            if !goes_on {
                return look;
            }
            look
        } else {
            self.follow_other_computers_on_page()
        };
        if self.is_question_answered() {
            return arrived;
        }
        // Files that have arrived can change the balance: then it is shown before it counts.
        if let Some(preview) = self.follow_preview() {
            return Task::batch([arrived, preview]);
        }
        if self.preview() != shown {
            return arrived;
        }
        Task::batch([arrived, self.save_setup()])
    }

    /// Whether the last page has everything, also the balance or why there is none.
    pub(crate) fn can_finish(&self) -> bool {
        self.can_confirm_work() && self.preview() != Preview::Loading
    }

    /// Whether Enter is the orange button. The page before says which values its button confirms, so
    /// it has to be read and pressed.
    pub(in crate::app) fn is_next_on_enter(&self) -> bool {
        matches!(self.setup.step, Some(SetupStep::Start | SetupStep::Check))
    }

    /// Whether another computer has set up the folder.
    pub(crate) fn is_second_computer(&self) -> bool {
        self.setup.reason == SetupReason::SecondComputer
    }

    /// From the last page to the one where a line of it was entered, with everything that was typed.
    /// The settings of another computer are changed in the settings later.
    pub(super) fn change_on(&mut self, step: SetupStep) {
        if self.setup.step != Some(SetupStep::Check) || self.is_second_computer() {
            return;
        }
        if step == SetupStep::Work && !self.setup.is_changing() {
            self.open_work_fields();
        }
        self.setup.step = Some(step);
        self.setup.error = None;
        self.setup.start.error = None;
    }

    /// One page back, with everything that was typed; from the settings of another computer to the
    /// choice of the folder. Whoever uses the app already gets back into it from the page with the
    /// start day.
    pub(super) fn go_back(&mut self) -> Task<Message> {
        let step = match self.setup.step {
            Some(SetupStep::Start) if self.is_start_question() => {
                return self.leave_question();
            }
            Some(SetupStep::Work) if self.is_start_question() => {
                // Without the values that were typed there.
                self.setup.work_fields = WorkFields::Closed;
                self.setup.task = TaskChoice::Open;
                SetupStep::Check
            }
            Some(SetupStep::Folder) if self.setup.schema.has_way_back() => {
                return self.start_again();
            }
            Some(SetupStep::Start) => SetupStep::Work,
            Some(SetupStep::Check) if !self.is_second_computer() => SetupStep::Start,
            _ => return self.back_to_folder(),
        };
        self.setup.step = Some(step);
        self.setup.error = None;
        self.setup.start.error = None;
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_nothing_was_saved_is_said_in_plain_words() {
        use std::io::{Error, ErrorKind};
        let file = std::path::PathBuf::from("/portal/settings.json");
        let write = |source| StoreError::Write {
            path: file.clone(),
            source,
        };
        let of = |kind: ErrorKind| write(kind.into());
        let folder = StoreError::FolderMissing { path: file.clone() };
        for (e, reason) in [
            (of(ErrorKind::PermissionDenied), "you may not write there"),
            (of(ErrorKind::ReadOnlyFilesystem), "you may not write there"),
            (of(ErrorKind::StorageFull), "the disk is full"),
            (of(ErrorKind::QuotaExceeded), "the disk is full"),
            (of(ErrorKind::NotFound), "it is not there any more"),
            (folder, "it is not there any more"),
            (write(Error::other("The turret fell.")), "The turret fell"),
        ] {
            let text = not_saved_text(&e, Some(SetupStep::Check));
            let whole = format!(
                "Could not save in this folder: {reason}. Check the folder, then press \"Start\" again."
            );
            assert_eq!(text, whole);
        }
        // Page 3 has a button with another name.
        let text = not_saved_text(&of(ErrorKind::StorageFull), Some(SetupStep::Work));
        assert!(text.ends_with("then press the button again."), "{text}");
    }
}

//! The end of the setup: a last look into the data folder, and the first write into it.

use super::look::Anew;
use super::{FiguresOf, Preview, SetupReason, SetupStep, TaskChoice};
use crate::app::profile::ProfileSaveError;
use crate::app::{
    EasyHarvest, Message, PensumState, Task, ValidatedProfile, report, without_full_stop,
};
use easy_harvest_store::{StoreError, schema};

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
        let Some(is_new) = self.begin_in_folder(is_setup) else {
            return Task::none();
        };
        let before = self.settings.clone();
        // From here on the folder is written.
        let step = self.setup.step.take();
        let saved = if is_setup {
            self.store_first_profile(&profile)
        } else {
            self.save_profile(&profile)
        };
        match saved {
            Ok(()) => {}
            Err(e) => {
                // The page goes on asking for what is not saved. Half of it stays nowhere.
                if is_setup {
                    self.settings = before;
                }
                let e = match e {
                    ProfileSaveError::Half { source, before } => {
                        if self.setup.knows_history() {
                            self.take_back(before);
                        } else {
                            self.take_back_history(&profile);
                        }
                        source.into()
                    }
                    e => e,
                };
                self.take_back_number(is_new);
                self.pensum.set_settings_known(!is_setup);
                self.setup.step = step;
                self.setup.error = Some(match e.in_folder() {
                    Some(e) => not_saved_text(e, step),
                    None => format!("Save failed: {e}"),
                });
                return Task::none();
            }
        }
        if is_setup {
            return self.start_with_folder();
        }
        self.setup.is_changing = false;
        // They have confirmed them.
        self.set_figures_of(FiguresOf::User);
        self.fill_profile_form();
        self.open_day_page()
    }

    /// With `is_setup` the first write into the folder: its number, before anything else, and the
    /// copy of a history that was found. Returns whether the folder had no number; `None` when one
    /// of them could not be written, which the page says.
    pub(super) fn begin_in_folder(&mut self, is_setup: bool) -> Option<bool> {
        if !is_setup {
            return Some(false);
        }
        let is_new = self.write_number_or_say()?;
        if let Err(e) = self.keep_found_history() {
            self.take_back_number(is_new);
            self.say_not_saved(&e);
            return None;
        }
        Some(is_new)
    }

    /// Gives the folder the number of this version, also in place of a damaged one when the user has
    /// said so. Returns whether it had none; `None` when that failed, which the page says.
    pub(super) fn write_number_or_say(&mut self) -> Option<bool> {
        let dir = &self.settings.data_dir;
        let written = if self.setup.number.is_to_replace(dir) {
            schema::replace_damaged(dir)
        } else {
            schema::write(dir)
        };
        written.inspect_err(|e| self.say_not_saved(e)).ok()
    }

    fn say_not_saved(&mut self, e: &StoreError) {
        report(e);
        self.setup.error = Some(not_saved_text(e, self.setup.step));
    }

    /// Nothing was saved in the folder. The next look would take its number, if that `is_new`, for
    /// the first file of another computer. Where it stays, as beside files of the user, at least this
    /// run knows that nothing more is on its way.
    fn take_back_number(&mut self, is_new: bool) {
        if !is_new {
            return;
        }
        let dir = &self.settings.data_dir;
        let is_gone = schema::take_back(dir).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "the number of the folder was not removed again");
            false
        });
        if !is_gone && self.setup.anew.is_none() {
            self.setup.anew = Some(Anew::without_history(dir.clone()));
        }
    }

    /// Writes the facts and the settings into the folder.
    ///
    /// # Errors
    ///
    /// As [`Self::save_own_facts`].
    fn store_first_profile(&mut self, profile: &ValidatedProfile) -> Result<(), ProfileSaveError> {
        let known = self.facts_with(profile);
        let known = known.ok_or_else(|| self.without_facts())?;
        self.save_own_facts(&known, |settings| profile.put_into(settings))
    }

    /// After a save of `profile` into a folder without a history, which wrote the history but not
    /// the settings: removes the file again. The next look, or the one after a restart, would take
    /// it for the first file of another computer.
    fn take_back_history(&mut self, profile: &ValidatedProfile) {
        self.pensum = PensumState::before_setup();
        self.pensum.set_settings_known(true);
        let known = self.facts_with(profile);
        let ours = known.and_then(|known| self.first_history(&known, profile.weekly_hours));
        let dir = &self.settings.data_dir;
        let is_gone = ours.map(|ours| easy_harvest_store::pensum_history::take_back(dir, &ours));
        if let Some(Err(e)) = is_gone {
            tracing::warn!(error = %e, "the pensum history was not removed again");
            // At least this run knows that nothing more is on its way.
            self.setup.anew = Some(Anew::with_history(dir.clone()));
        }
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
        if step == SetupStep::Work && !self.setup.is_changing {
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
                self.setup.is_changing = false;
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

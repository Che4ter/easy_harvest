//! A folder that the user has typed, in the setup or in the settings, whose number is damaged. They
//! are asked as on the page of the folder in use, but nothing is written until the folder is taken.

use std::path::{Path, PathBuf};

use super::SchemaMsg;
use crate::app::data_folder::typed_folder;
use crate::app::{EasyHarvest, Message, SettingsMsg, SetupStep, Task};

/// The number of the typed folder, as far as the user has to say something about it.
#[derive(Default, PartialEq, Eq)]
pub(crate) enum TypedNumber {
    /// Nothing is known against it.
    #[default]
    Fine,
    Damaged,
    /// The question before this folder is used anyway is open.
    Asked,
    /// It is replaced when this folder is taken.
    Replace(PathBuf),
}

impl TypedNumber {
    /// Whether the question is open; `None` when there is nothing to ask.
    pub(crate) const fn is_asking(&self) -> Option<bool> {
        match self {
            Self::Fine | Self::Replace(_) => None,
            Self::Damaged => Some(false),
            Self::Asked => Some(true),
        }
    }

    /// Whether the user wants to use `dir` anyway.
    pub(in crate::app) fn is_to_replace(&self, dir: &Path) -> bool {
        matches!(self, Self::Replace(chosen) if chosen == dir)
    }

    /// A look into the typed folder `dir` has found that its number `is_damaged` or not. Anything else
    /// than the damaged number takes the yes back: the next damaged one can stand for a higher one.
    pub(in crate::app) fn follow_look(&mut self, dir: &Path, is_damaged: bool) {
        if !is_damaged {
            *self = Self::Fine;
        } else if *self == Self::Fine || matches!(self, Self::Replace(chosen) if chosen != dir) {
            *self = Self::Damaged;
        }
    }
}

impl EasyHarvest {
    /// What the user says to the folder in the field.
    pub(super) fn update_typed_folder(&mut self, msg: &SchemaMsg) -> Task<Message> {
        let number = &mut self.setup.number;
        let Some(is_asking) = number.is_asking() else {
            return Task::none();
        };
        match msg {
            SchemaMsg::AskToUse => *number = TypedNumber::Asked,
            SchemaMsg::CancelUse => *number = TypedNumber::Damaged,
            SchemaMsg::Use if is_asking => {
                if let Ok(dir) = typed_folder(&self.settings_form.data_dir_input) {
                    self.setup.number = TypedNumber::Replace(dir);
                    return self.go_on_in_typed_folder();
                }
            }
            SchemaMsg::TryAgain if self.is_setup_open() => return self.look_into_folder(),
            SchemaMsg::TryAgain => return self.go_on_in_typed_folder(),
            SchemaMsg::Use
            | SchemaMsg::Looked(_)
            | SchemaMsg::OpenReleases
            | SchemaMsg::ChooseFolder => {}
        }
        Task::none()
    }

    /// The button of the page with the field: "Continue" in the setup, "Apply" in the settings.
    fn go_on_in_typed_folder(&mut self) -> Task<Message> {
        if self.setup.step == Some(SetupStep::Folder) {
            self.use_typed_folder()
        } else {
            self.handle(Message::Settings(SettingsMsg::SaveDataDir))
        }
    }
}

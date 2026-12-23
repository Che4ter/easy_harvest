//! The Harvest web address the user types, in the settings and in the wizard.

use super::{EasyHarvest, Message, Task};
use easy_harvest_core::unsubmitted::harvest_address;

#[cfg(test)]
mod tests;

/// The typed text is no Harvest site. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
#[error("Enter the address like yourcompany.harvestapp.com.")]
pub(super) struct NoHarvestAddress;

impl EasyHarvest {
    pub(super) fn on_settings_web_address_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.web_address_input = v;
        self.settings_form.web_address_error = None;
        Task::none()
    }

    /// Takes the typed address into the settings, without saving them; an empty field removes it.
    ///
    /// # Errors
    ///
    /// - [`NoHarvestAddress`] when the text is no Harvest site; the settings stay as they were.
    pub(super) fn use_typed_web_address(&mut self) -> Result<(), NoHarvestAddress> {
        let typed = self.settings_form.web_address_input.trim();
        let address = harvest_address(typed);
        if address.is_none() && !typed.is_empty() {
            return Err(NoHarvestAddress);
        }
        self.settings_form.web_address_input = address.clone().unwrap_or_default();
        self.settings.harvest_web_address = address;
        Ok(())
    }

    /// Saves the typed address, or says at its field why not.
    pub(super) fn on_settings_save_web_address(&mut self) -> Task<Message> {
        let used = self.use_typed_web_address();
        self.settings_form.web_address_error = used.as_ref().err().map(ToString::to_string);
        if used.is_ok() {
            self.save_settings_or_warn();
        }
        Task::none()
    }
}

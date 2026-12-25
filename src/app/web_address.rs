//! The Harvest web address the user types, in the settings.

use super::{EasyHarvest, Message, Task};
use easy_harvest_core::unsubmitted::harvest_address;

#[cfg(test)]
mod tests;

/// The typed text is no Harvest site. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
#[error("Enter the address like yourcompany.harvestapp.com.")]
struct NoHarvestAddress;

impl EasyHarvest {
    pub(super) fn on_settings_web_address_changed(&mut self, v: String) -> Task<Message> {
        self.settings_form.web_address_input = v;
        self.settings_form.web_address_error = None;
        Task::none()
    }

    /// The typed address; `None` for an empty field, which removes it.
    ///
    /// # Errors
    ///
    /// - [`NoHarvestAddress`] when the text is no Harvest site.
    fn typed_web_address(&self) -> Result<Option<String>, NoHarvestAddress> {
        let typed = self.settings_form.web_address_input.trim();
        let address = harvest_address(typed);
        if address.is_none() && !typed.is_empty() {
            return Err(NoHarvestAddress);
        }
        Ok(address)
    }

    /// Saves the typed address, or says at its field why it is none.
    pub(super) fn on_settings_save_web_address(&mut self) -> Task<Message> {
        let typed = self.typed_web_address();
        self.settings_form.web_address_error = typed.as_ref().err().map(ToString::to_string);
        let Ok(address) = typed else {
            return Task::none();
        };
        let shown = address.clone().unwrap_or_default();
        if self.change_settings_or_warn(|settings| settings.harvest_web_address = address) {
            self.settings_form.web_address_input = shown;
        }
        Task::none()
    }
}

//! The red banner of the app: what it says, and what closing it means.

use std::fmt::Display;

use super::{EasyHarvest, Message, Task};

mod notices;
#[cfg(test)]
mod tests;

pub(crate) use notices::{Notices, Topic};

/// The notices above the page that the user can close.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Notice {
    /// The advice about an old plaintext file with a token.
    OldToken,
    /// The lines of the red banner.
    Errors,
}

impl EasyHarvest {
    /// [`Notices::outcome`] in the banner of the app.
    pub(super) fn note_outcome<T, E: Display>(
        &mut self,
        topic: Topic,
        what: &str,
        result: &Result<T, E>,
    ) {
        self.notices.outcome(topic, what, result);
    }

    /// [`Self::note_outcome`] of something the clock tries again and again: a line that the user
    /// closed stays closed until it has worked once.
    pub(super) fn note_repeated<T, E: Display>(
        &mut self,
        topic: Topic,
        what: &str,
        result: &Result<T, E>,
    ) {
        if result.is_ok() {
            self.notices.forget_closed(topic);
        }
        self.note_outcome(topic, what, result);
        self.notices.hide_closed();
    }

    /// Before something the user wants: what fails now is said, whatever was closed before.
    pub(super) fn say_closed_lines_again(&mut self) {
        self.notices.forget_all_closed();
    }

    /// Empties the banner before a new page or folder, whose failures are all said. What the split
    /// at midnight has said during this message stays.
    pub(super) fn clear_banner(&mut self) {
        self.notices.clear();
        self.notices.append((*self.midnight.unseen).clone());
        self.say_closed_lines_again();
    }

    /// Runs `start` for the clock: nobody has pressed anything, so closed lines stay closed.
    pub(super) fn by_clock(
        &mut self,
        start: impl FnOnce(&mut Self) -> Task<Message>,
    ) -> Task<Message> {
        let closed = self.notices.closed();
        let task = start(self);
        self.notices.set_closed(closed);
        task
    }

    pub(super) fn on_notice_closed(&mut self, notice: Notice) {
        match notice {
            Notice::OldToken => self.old_token_notice = None,
            Notice::Errors => {
                // Not the lines that the setup says itself at the moment.
                let is_shown = self.shows_in_banner();
                let is_older_version = self.notices.topics().contains(&Topic::OlderVersion)
                    && is_shown(Topic::OlderVersion);
                let has_copies = self.notices.topics().contains(&Topic::ConflictCopies)
                    && is_shown(Topic::ConflictCopies);
                self.notices.close(is_shown);
                if is_older_version {
                    self.close_older_version();
                }
                if has_copies {
                    self.notices.copies.close();
                    self.notices.forget_closed(Topic::ConflictCopies);
                }
            }
        }
    }
}

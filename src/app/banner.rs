//! The lines of the red banner, one for each thing that can go wrong.

use std::fmt::Display;

use super::startup::{remove_banner_lines, replace_banner_line};
use super::{EasyHarvest, Message, Task};

#[cfg(test)]
mod tests;

/// The notices above the page that the user can close.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Notice {
    /// The advice about an old plaintext file with a token.
    OldToken,
    /// The lines of the red banner.
    Errors,
}

/// Notes in `banner` how something ended. A failure is the line "`what`: cause" in the place of an
/// earlier one of the same thing, and a success removes that line. The other lines stay.
pub(super) fn note_outcome<T, E: Display>(
    banner: &mut Option<String>,
    what: &str,
    result: &Result<T, E>,
) {
    let start = format!("{what}: ");
    let is_same = |line: &str| line.starts_with(&start);
    match result {
        Ok(_) => remove_banner_lines(banner, is_same),
        Err(e) => {
            let cause = e.to_string().lines().collect::<Vec<_>>().join(" ");
            replace_banner_line(banner, is_same, &format!("{start}{cause}"));
        }
    }
}

impl EasyHarvest {
    /// [`note_outcome`] in the banner of the app.
    pub(super) fn note_outcome<T, E: Display>(&mut self, what: &str, result: &Result<T, E>) {
        note_outcome(&mut self.error_banner, what, result);
    }

    /// [`Self::note_outcome`] of something the clock tries again and again: a line that the user
    /// closed stays closed until it has worked once.
    pub(super) fn note_repeated<T, E: Display>(&mut self, what: &str, result: &Result<T, E>) {
        if result.is_ok() {
            self.forget_closed_lines(|line| line.starts_with(what));
        }
        self.note_outcome(what, result);
        self.hide_closed_lines();
    }

    /// Takes away again what the clock has added although the user closed it.
    pub(super) fn hide_closed_lines(&mut self) {
        let closed = &self.account_requests.closed_lines;
        remove_banner_lines(&mut self.error_banner, |line| {
            closed.iter().any(|old| old == line)
        });
    }

    pub(super) fn forget_closed_lines(&mut self, is_over: impl Fn(&str) -> bool) {
        let closed = &mut self.account_requests.closed_lines;
        closed.retain(|line| !is_over(line));
    }

    /// Before something the user wants: what fails now is said, whatever was closed before.
    pub(super) fn say_closed_lines_again(&mut self) {
        self.account_requests.closed_lines.clear();
    }

    /// Empties the banner before a new page or folder, whose failures are all said.
    pub(super) fn clear_banner(&mut self) {
        self.error_banner = None;
        self.say_closed_lines_again();
    }

    /// Runs `start` for the clock: nobody has pressed anything, so closed lines stay closed.
    pub(super) fn by_clock(
        &mut self,
        start: impl FnOnce(&mut Self) -> Task<Message>,
    ) -> Task<Message> {
        let closed = self.account_requests.closed_lines.clone();
        let task = start(self);
        self.account_requests.closed_lines = closed;
        task
    }

    pub(super) fn on_notice_closed(&mut self, notice: Notice) {
        match notice {
            Notice::OldToken => self.old_token_notice = None,
            Notice::Errors => {
                // Not the lines that the setup says itself at the moment.
                let shown = self.banner_text().unwrap_or_default();
                let is_shown = |line: &str| shown.lines().any(|closed| closed == line);
                remove_banner_lines(&mut self.error_banner, is_shown);
                let closed = &mut self.account_requests.closed_lines;
                closed.extend(shown.lines().map(ToOwned::to_owned));
            }
        }
    }
}

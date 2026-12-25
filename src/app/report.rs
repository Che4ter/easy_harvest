//! The one place that turns an error into the text for the user and the line for the log.

use std::error::Error;

use easy_harvest_harvest::client::HarvestError;
use easy_harvest_store::StoreError;
use easy_harvest_update::installer::UpdateError;

#[cfg(test)]
mod tests;

/// Log an error and return the text to show the user.
///
/// A `StoreError` adds the file it was working on as the `path` field, which `Display` leaves
/// out. Never pass a value that holds a secret or a response body.
pub(crate) fn report(e: &(dyn Error + 'static)) -> String {
    let path = e.downcast_ref::<StoreError>().and_then(StoreError::path);
    let text = full_text(e);
    if let Some(path) = path {
        tracing::error!(error = %text, path = %path.display(), "operation failed");
    } else {
        tracing::error!(error = %text, "operation failed");
    }
    e.to_string()
}

/// The text of an error inside a sentence: some of them are sentences themselves.
pub(crate) fn without_full_stop(text: &str) -> &str {
    text.trim_end_matches('.')
}

/// `e` for the log: its text, and the causes where the text leaves them out. That is so for
/// failed requests; the text of any other error holds its cause (ADR-0004).
pub(crate) fn full_text(e: &(dyn Error + 'static)) -> String {
    let mut text = e.to_string();
    let mut cause = (e.is::<HarvestError>() || e.is::<UpdateError>())
        .then(|| e.source())
        .flatten();
    while let Some(e) = cause {
        text = format!("{text} <- {e}");
        cause = e.source();
    }
    text
}

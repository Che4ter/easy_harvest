//! What a page has of the data it asks Harvest for.

/// Made for each drawing from the data and from whether a request runs, and stored nowhere: a page
/// that kept one could say "Loading…" while nothing is on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Load<T> {
    /// Nothing was asked for, or it did not come.
    NotLoaded,
    Loading,
    Loaded(T),
}

impl<T> Load<T> {
    /// `data` counts only while no request runs.
    pub(super) fn of(data: Option<T>, is_loading: bool) -> Self {
        if is_loading {
            Self::Loading
        } else {
            data.map_or(Self::NotLoaded, Self::Loaded)
        }
    }
}

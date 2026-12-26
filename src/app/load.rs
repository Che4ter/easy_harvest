//! What a page has of the data it asks Harvest for.

/// Made for each drawing from the data and from whether a request runs, and stored nowhere: a page
/// that kept one could say "Loading…" while nothing is on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Load<T> {
    /// Nothing was asked for, or it did not come.
    NotLoaded,
    Loading,
    /// It is there, but the bookings of an earlier year are on their way or wait for their turn.
    LoadingYears,
    /// It is there, but those of an earlier year did not come, or nobody can ask for them.
    YearsMissing,
    /// It is there, but nothing is known of the person, for this reason.
    NoEntry(&'static str),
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

    /// What `next` makes of the data.
    pub(crate) fn and_then<U>(self, next: impl FnOnce(T) -> Load<U>) -> Load<U> {
        match self {
            Self::NotLoaded => Load::NotLoaded,
            Self::Loading => Load::Loading,
            Self::LoadingYears => Load::LoadingYears,
            Self::YearsMissing => Load::YearsMissing,
            Self::NoEntry(why) => Load::NoEntry(why),
            Self::Loaded(data) => next(data),
        }
    }

    pub(crate) fn map<U>(self, change: impl FnOnce(T) -> U) -> Load<U> {
        self.and_then(|data| Load::Loaded(change(data)))
    }
}

//! What a year starts with.

/// What a known year starts with, in days and hours. It is calculated from facts whenever it is
/// needed and never saved, so it is not `Serialize`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YearStart {
    pub vacation_days: f64,
    pub overtime_hours: f64,
    pub origin: Origin,
}

/// Where a [`YearStart`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The year starts with 0: it is the first one, or nothing is known of the years before.
    Nothing,
    /// A figure the user entered.
    Typed,
    /// A figure an older version calculated.
    Imported,
    /// What the year before left.
    Calculated,
}

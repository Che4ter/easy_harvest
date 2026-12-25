use easy_harvest_core::time::{LocalDateTime, Timestamp, Zone};
use std::ffi::OsStr;
use std::path::Path;

/// Where the app reads the current instant from (ADR-0005): the system clock,
/// or a fixed instant in tests. A plain enum, not a trait object.
#[derive(Debug, Clone)]
pub(crate) enum Clock {
    /// The system clock and the system time zone.
    System,
    /// A fixed instant, read at UTC+0.
    #[cfg(test)]
    Fixed(Timestamp),
    /// A fixed instant in a given zone, for tests that need daylight saving or a non-UTC offset.
    #[cfg(test)]
    FixedIn(Timestamp, Zone),
}

impl Clock {
    /// The current instant on this clock.
    #[must_use]
    pub(crate) fn now(&self) -> Timestamp {
        match self {
            Self::System => system_now(),
            #[cfg(test)]
            Self::Fixed(instant) | Self::FixedIn(instant, _) => *instant,
        }
    }

    /// The clock's time zone: the system zone, and in tests UTC for
    /// a fixed clock, or the zone it carries.
    #[must_use]
    pub(crate) fn zone(&self) -> Zone {
        match self {
            Self::System => system_zone(),
            #[cfg(test)]
            Self::Fixed(_) => Zone::utc(),
            #[cfg(test)]
            Self::FixedIn(_, zone) => zone.clone(),
        }
    }

    /// One consistent read: the instant, the zone, and the instant's wall-clock time in that zone.
    #[must_use]
    pub(crate) fn read(&self) -> (Timestamp, Zone, LocalDateTime) {
        let instant = self.now();
        let zone = self.zone();
        let local = zone.local(instant);
        (instant, zone, local)
    }
}

/// The current instant: the one clock read of the program (ADR-0005). Local
/// values come from the zone of the `Clock`.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the one place that reads the system clock (ADR-0005)"
)]
pub fn system_now() -> Timestamp {
    Timestamp::from_system_time(std::time::SystemTime::now())
}

/// The zone of this computer. Without any setting Linux runs in UTC (localtime(5)), so that is
/// known; only a zone that is set and cannot be read is unknown.
fn system_zone() -> Zone {
    let zone = Zone::system();
    let tz = std::env::var_os("TZ");
    if zone.is_unknown()
        && cfg!(target_os = "linux")
        && no_zone_is_set(tz.as_deref(), Path::new("/etc/localtime"))
    {
        return Zone::utc();
    }
    zone
}

/// Whether neither `tz`, the variable `TZ`, nor the file `localtime` names a zone.
fn no_zone_is_set(tz: Option<&OsStr>, localtime: &Path) -> bool {
    // Not `exists`, which follows a link: one to a missing file is a setting too.
    let no_file = |e: std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    tz.is_none() && localtime.symlink_metadata().is_err_and(no_file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_that_cannot_be_read_is_set_all_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let localtime = dir.path().join("localtime");
        assert!(no_zone_is_set(None, &localtime));
        assert!(!no_zone_is_set(
            Some(OsStr::new("Mars/Olympus")),
            &localtime
        ));
        std::fs::write(&localtime, "cake").unwrap();
        assert!(!no_zone_is_set(None, &localtime));
    }

    /// The zone database may be missing, so that the link leads nowhere.
    #[cfg(unix)]
    #[test]
    fn a_link_to_a_missing_zone_is_a_zone_that_is_set() {
        let dir = tempfile::tempdir().unwrap();
        let localtime = dir.path().join("localtime");
        std::os::unix::fs::symlink("/nowhere/zoneinfo/Europe/Zurich", &localtime).unwrap();
        assert!(!no_zone_is_set(None, &localtime));
    }
}

use easy_harvest_core::time::{LocalDateTime, Timestamp, Zone};

/// Where the app reads the current instant from (ADR-0005): the system clock,
/// or a fixed instant for tests. A plain enum, not a trait object.
#[derive(Debug, Clone)]
pub enum Clock {
    /// The system clock and the system time zone.
    System,
    /// A fixed instant, read at UTC+0.
    Fixed(Timestamp),
    /// A fixed instant in a given zone, for tests that need daylight saving or a non-UTC offset.
    FixedIn(Timestamp, Zone),
}

impl Clock {
    /// The current instant on this clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        match self {
            Self::System => system_now(),
            Self::Fixed(instant) | Self::FixedIn(instant, _) => *instant,
        }
    }

    /// The clock's time zone: the system zone, UTC for a fixed clock, or the
    /// zone a [`Clock::FixedIn`] carries.
    #[must_use]
    pub fn zone(&self) -> Zone {
        match self {
            Self::System => Zone::system(),
            Self::Fixed(_) => Zone::utc(),
            Self::FixedIn(_, zone) => zone.clone(),
        }
    }

    /// One consistent read: the instant, the zone, and the instant's wall-clock time in that zone.
    #[must_use]
    pub fn read(&self) -> (Timestamp, Zone, LocalDateTime) {
        let instant = self.now();
        let zone = self.zone();
        let local = zone.local(instant);
        (instant, zone, local)
    }

    /// `instant` (read from this clock) as wall-clock time in the clock's zone.
    #[must_use]
    pub fn local_at(&self, instant: Timestamp) -> LocalDateTime {
        self.zone().local(instant)
    }
}

/// The current instant: the one clock read of the program (ADR-0005). Local
/// values come from [`Timestamp::to_local`].
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the one place that reads the system clock (ADR-0005)"
)]
pub fn system_now() -> Timestamp {
    Timestamp::from_system_time(std::time::SystemTime::now())
}

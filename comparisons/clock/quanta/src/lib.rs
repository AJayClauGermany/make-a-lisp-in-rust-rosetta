//! The `quanta` clock: `time-ms` from the CPU's timestamp counter.
//!
//! The counter knows nothing of dates, so the wall-clock time is read once
//! and elapsed time added to it. Unlike the other clocks this one cannot jump
//! when the system time is changed, which is what timing a program wants.

use std::time::SystemTime;

use mal_traits::parts::Clock;
use mal_traits::{CrateRef, part_row};
use quanta::Instant;

/// Counts from the wall-clock time at which it was created.
#[derive(Debug, Clone)]
pub struct QuantaClock {
    clock: quanta::Clock,
    started: Instant,
    started_at: SystemTime,
}

part_row! {
    QuantaClock: Clock, "quanta",
    &[CrateRef::new("quanta", "0.12.6", "https://github.com/metrics-rs/quanta")],
    "TSC-based and monotonic, anchored to the wall clock once"
}

impl Default for QuantaClock {
    fn default() -> Self {
        let clock = quanta::Clock::new();
        Self {
            started: clock.now(),
            started_at: SystemTime::now(),
            clock,
        }
    }
}

impl Clock for QuantaClock {
    fn now_ms(&self) -> Result<i64, String> {
        let now = self.started_at + self.clock.now().duration_since(self.started);
        let ms = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis();
        i64::try_from(ms).map_err(|_| "clock out of range".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_clock(&QuantaClock::default());
    }
}

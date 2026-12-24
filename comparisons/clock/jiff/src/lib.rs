//! The `jiff` clock: `time-ms` from a calendar library.

use mal_traits::parts::Clock;
use mal_traits::{CrateRef, part_row};

/// Reads the time as a [`jiff::Timestamp`].
#[derive(Debug, Clone, Copy, Default)]
pub struct JiffClock;

part_row! {
    JiffClock: Clock, "jiff",
    &[CrateRef::new("jiff", "1.1.1", "https://github.com/BurntSushi/jiff")],
    "Timestamp::now().as_millisecond(): no arithmetic, no conversion"
}

impl Clock for JiffClock {
    fn now_ms(&self) -> Result<i64, String> {
        Ok(jiff::Timestamp::now().as_millisecond())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_clock(&JiffClock);
    }
}

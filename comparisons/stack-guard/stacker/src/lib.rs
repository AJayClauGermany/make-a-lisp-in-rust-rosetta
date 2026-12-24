//! The `stacker` stack guard: moves evaluation to a new stack segment when
//! the current one runs low, so nesting is limited by memory instead.

use mal_traits::parts::{DepthExceeded, StackGuard};
use mal_traits::{CrateRef, part_row};

/// Grows the stack when evaluation is about to run out of it.
///
/// A program that recurses without end now fills memory instead of aborting
/// at the end of the stack; combine it with a limit where that matters.
#[derive(Debug, Clone, Copy, Default)]
pub struct StackerGuard;

part_row! {
    StackerGuard: StackGuard, "stacker",
    &[CrateRef::new("stacker", "0.1.25", "https://github.com/rust-lang/stacker")],
    "maybe_grow around every nested evaluation; depth limited by memory"
}

/// Grow when less than this is left. It has to cover everything between two
/// nested evaluations, built-ins such as `map` included, in a debug build.
const RED_ZONE: usize = 128 * 1024;
/// How much to grow by.
const SEGMENT: usize = 2 * 1024 * 1024;

impl StackGuard for StackerGuard {
    fn enter<R>(&self, f: impl FnOnce() -> R) -> Result<R, DepthExceeded> {
        Ok(stacker::maybe_grow(RED_ZONE, SEGMENT, f))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_stack_guard(&StackerGuard);
    }

    #[test]
    fn nests_deeper_than_the_stack() {
        fn nest(levels: u32) -> u32 {
            // Make every level use a kilobyte the optimiser cannot remove.
            let frame = std::hint::black_box([1u8; 1024]);
            if levels == 0 {
                return 0;
            }
            let below = StackerGuard.enter(|| nest(levels - 1));
            below.expect("stacker never refuses") + u32::from(frame[0])
        }
        // 50 MB of frames on a test thread's 2 MB stack.
        assert_eq!(nest(50_000), 50_000);
    }
}

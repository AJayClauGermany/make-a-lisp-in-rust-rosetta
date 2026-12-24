//! Harnesses that run each workload once and count something exact, instead of
//! timing it many times.
//!
//! Both warm the workload up with one unmeasured iteration, so buffers have
//! grown and symbols are interned: what is counted is the steady state, as it
//! is for Criterion. Both print one tab-separated line per workload, which
//! `cargo xtask measure` reads.

use std::hint::black_box;

use crate::{GroupId, Harness, Input};

/// The filter of a counting harness: the first argument that is not a flag,
/// as Criterion does it, so `cargo bench` and `cargo test` flags are ignored.
#[derive(Debug, Clone, Default)]
struct Filter(Option<String>);

impl Filter {
    fn from_args() -> Self {
        Self(std::env::args().skip(1).find(|arg| !arg.starts_with('-')))
    }

    /// The full id of the workload, if it is wanted.
    fn wants(&self, id: &GroupId, workload: &str) -> Option<String> {
        let full = format!("{id}/{workload}");
        self.0
            .as_ref()
            .is_none_or(|filter| full.contains(filter.as_str()))
            .then_some(full)
    }
}

/// Counts heap allocations with [dhat](https://docs.rs/dhat). The binary has to
/// install [`CountingAllocator`](crate::CountingAllocator) as its global
/// allocator.
#[derive(Debug)]
pub struct Allocations(Filter);

/// The columns [`Allocations`] prints.
pub const ALLOCATIONS_HEADER: &str = "workload\tblocks\tbytes\tpeak_bytes";

impl Allocations {
    /// Print the header, and measure the workloads the command line asks for.
    pub fn from_args() -> Self {
        println!("{ALLOCATIONS_HEADER}");
        Self(Filter::from_args())
    }

    /// Count what `routine` allocates. What it returns is dropped after the
    /// count is read, so it is part of the peak.
    fn count<T>(workload: &str, routine: impl FnOnce() -> T) {
        let profiler = dhat::Profiler::builder().testing().build();
        let out = black_box(routine());
        let stats = dhat::HeapStats::get();
        drop(profiler);
        drop(out);
        println!(
            "{workload}\t{}\t{}\t{}",
            stats.total_blocks, stats.total_bytes, stats.max_bytes
        );
    }
}

impl Harness for Allocations {
    fn repeat<T, R: FnMut() -> T>(
        &mut self,
        id: &GroupId,
        workload: &str,
        _: Option<Input>,
        mut prepare: impl FnMut() -> R,
    ) {
        if let Some(name) = self.0.wants(id, workload) {
            let mut routine = prepare();
            drop(black_box(routine()));
            Self::count(&name, routine);
        }
    }

    fn batched<I, T, S: FnMut() -> I, R: FnMut(I) -> T>(
        &mut self,
        id: &GroupId,
        workload: &str,
        _: Option<Input>,
        mut prepare: impl FnMut() -> (S, R),
    ) {
        if let Some(name) = self.0.wants(id, workload) {
            let (mut setup, mut routine) = prepare();
            drop(black_box(routine(setup())));
            let input = setup();
            Self::count(&name, || routine(input));
        }
    }
}

/// Marks each workload for Valgrind's callgrind, which counts instructions
/// and simulates the caches.
///
/// Callgrind is told to zero its counters on entering [`MEASURED`] and to write
/// them out on leaving it, so one process measures every workload: the nth
/// dump belongs to the nth line printed. Outside Valgrind this runs every
/// workload twice and measures nothing, which makes it a smoke test.
#[derive(Debug)]
pub struct Instructions(Filter);

/// The column [`Instructions`] prints; the numbers are in callgrind's dumps.
pub const INSTRUCTIONS_HEADER: &str = "workload";

/// The function callgrind's `--zero-before` and `--dump-after` have to name.
pub const MEASURED: &str = "mal_bench::counting::measured";

/// Everything callgrind counts happens inside a call of this. Not generic, so
/// that its symbol is exactly [`MEASURED`].
#[inline(never)]
fn measured(routine: &mut dyn FnMut()) {
    routine();
}

impl Instructions {
    /// Print the header, and measure the workloads the command line asks for.
    pub fn from_args() -> Self {
        println!("{INSTRUCTIONS_HEADER}");
        Self(Filter::from_args())
    }
}

impl Harness for Instructions {
    fn repeat<T, R: FnMut() -> T>(
        &mut self,
        id: &GroupId,
        workload: &str,
        _: Option<Input>,
        mut prepare: impl FnMut() -> R,
    ) {
        if let Some(name) = self.0.wants(id, workload) {
            let mut routine = prepare();
            drop(black_box(routine()));
            measured(&mut || drop(black_box(routine())));
            println!("{name}");
        }
    }

    fn batched<I, T, S: FnMut() -> I, R: FnMut(I) -> T>(
        &mut self,
        id: &GroupId,
        workload: &str,
        _: Option<Input>,
        mut prepare: impl FnMut() -> (S, R),
    ) {
        if let Some(name) = self.0.wants(id, workload) {
            let (mut setup, mut routine) = prepare();
            drop(black_box(routine(setup())));
            let mut input = Some(setup());
            let mut out = None;
            measured(&mut || out = input.take().map(&mut routine));
            drop(black_box(out));
            println!("{name}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_measured_function_is_where_callgrind_is_told_to_look() {
        let path = std::any::type_name_of_val(&measured);
        assert_eq!(path, MEASURED);
    }

    #[test]
    fn filters_match_anywhere_in_the_id() {
        let id = GroupId::new("reader", "nom");
        let all = Filter(None);
        assert_eq!(all.wants(&id, "w/x").as_deref(), Some("reader/nom/w/x"));
        assert!(Filter(Some("nom/w".into())).wants(&id, "w/x").is_some());
        assert!(Filter(Some("env/".into())).wants(&id, "w/x").is_none());
    }
}

//! Heap allocations of every row and part, on the workloads they are timed on
//! and at growing sizes. An argument is a filter on the workload id. With
//! `MAL_STACKS` set, those of the stacks it names instead (see `stacks.rs`).
//!
//! This is a binary of its own because the counting allocator is slow: it must
//! not be anywhere near a timing. `cargo xtask measure alloc` records a run.

mod suite;

#[global_allocator]
static ALLOCATOR: mal_bench::CountingAllocator = mal_bench::CountingAllocator;

fn main() {
    let mut allocations = mal_bench::Allocations::from_args();
    if let Some(set) = suite::stacks::wanted() {
        return suite::stacks::all(&mut allocations, set);
    }
    suite::components::all(&mut allocations);
    suite::parts::all(&mut allocations);
    suite::scaling::all(&mut allocations);
}

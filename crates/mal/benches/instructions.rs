//! Instructions executed by every row and part, on the workloads they are timed
//! on. An argument is a filter on the workload id. With `MAL_STACKS` set, by the
//! stacks it names instead (see `stacks.rs`).
//!
//! On its own this only runs the workloads. `cargo xtask measure instr` runs it
//! under Valgrind's callgrind, which does the counting, and records a run.

mod suite;

fn main() {
    let mut instructions = mal_bench::Instructions::from_args();
    if let Some(set) = suite::stacks::wanted() {
        return suite::stacks::all(&mut instructions, set);
    }
    suite::components::all(&mut instructions);
    suite::parts::all(&mut instructions);
}

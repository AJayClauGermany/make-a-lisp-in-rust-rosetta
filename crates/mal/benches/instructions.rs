//! Instructions executed by every row and part, on the workloads they are timed
//! on. An argument is a filter on the workload id. Whole stacks are counted by
//! `stack_instructions.rs`.
//!
//! On its own this only runs the workloads. `cargo xtask measure instr` runs it
//! under Valgrind's callgrind, which does the counting, and records a run.

mod suite;

fn main() {
    let mut instructions = mal_bench::Instructions::from_args();
    suite::components::all(&mut instructions);
    suite::parts::all(&mut instructions);
}

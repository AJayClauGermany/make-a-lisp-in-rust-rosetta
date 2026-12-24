//! Instructions executed by whole interpreters: the stacks `MAL_STACKS` names
//! (see `stacks.rs`), or the sweep. An argument is a filter on the workload id.
//!
//! Not part of `instructions.rs`, because what else is in a binary changes the
//! counts. A row or part that is also measured on its own is called from two
//! places, so it is no longer inlined into the stacks: with both in one binary,
//! every stack with a single part cost 2 to 3% more than its product with others.

mod suite;

use mal::stack::StackSet;

fn main() {
    let mut instructions = mal_bench::Instructions::from_args();
    let set = suite::stacks::wanted().unwrap_or_else(StackSet::sweep);
    suite::stacks::all(&mut instructions, set);
}

//! The stack benchmarks: whole interpreters built from combinations of rows.
//!
//! Which stacks are measured is chosen at run time by `MAL_STACKS` (see
//! `mal::stack::StackSet` for the spec): unset, it is the sweep (the `std`
//! stack and every row swapped into it alone); otherwise the named
//! combinations, plus the single-row stacks they are made of, so the report
//! can say whether rows interact. Combinations of more than one non-`std`
//! row need the `matrix` feature, and combinations of the parts inside one
//! component the `matrix-parts` feature:
//!
//! ```text
//! cargo bench -p mal --bench stacks
//! MAL_STACKS='reader=nom,winnow env=*' cargo bench -p mal --bench stacks --features matrix
//! MAL_STACKS='symbols=* hasher=*' cargo bench -p mal --bench stacks --features matrix-parts
//! ```
//!
//! `cargo xtask bench --stacks <SPEC>` does this and records the run.

// `criterion_group!` expands to an undocumented public function.
#![allow(missing_docs)]

mod suite;

use criterion::{Criterion, criterion_group, criterion_main};
use mal::stack::StackSet;

fn stacks(c: &mut Criterion) {
    let set = suite::stacks::wanted().unwrap_or_else(StackSet::sweep);
    suite::stacks::all(c, set);
}

criterion_group!(benches, stacks);
criterion_main!(benches);

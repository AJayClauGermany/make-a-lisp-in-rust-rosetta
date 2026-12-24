//! Run time at growing input sizes (`suite::scaling`).
//!
//! `cargo xtask measure scale` records a run.

// `criterion_group!` expands to an undocumented public function.
#![allow(missing_docs)]

mod suite;

use criterion::{Criterion, criterion_group, criterion_main};

fn all(c: &mut Criterion) {
    suite::scaling::all(c);
}

criterion_group!(benches, all);
criterion_main!(benches);

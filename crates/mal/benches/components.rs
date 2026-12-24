//! Run time of the component rows (`suite::components`).
//!
//! `cargo xtask bench` records a run and regenerates the results page.

// `criterion_group!` expands to an undocumented public function.
#![allow(missing_docs)]

mod suite;

use criterion::{Criterion, criterion_group, criterion_main};

fn all(c: &mut Criterion) {
    suite::components::all(c);
}

criterion_group!(benches, all);
criterion_main!(benches);

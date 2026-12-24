//! Run time of the parts inside the components (`suite::parts`).
//!
//! `cargo xtask bench --parts` records a run.

// `criterion_group!` expands to an undocumented public function.
#![allow(missing_docs)]

mod suite;

use criterion::{Criterion, criterion_group, criterion_main};

fn all(c: &mut Criterion) {
    suite::parts::all(c);
}

criterion_group!(benches, all);
criterion_main!(benches);

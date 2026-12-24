//! The stack benchmarks: whole interpreters built from combinations of rows.
//!
//! Which stacks are measured is chosen at run time by `MAL_STACKS` (see
//! `mal::stack::StackSet` for the spec): unset, it is the sweep (the `std`
//! stack and every row swapped into it alone); otherwise the named
//! combinations, plus the single-row stacks they are made of, so the report
//! can say whether rows interact. Combinations of more than one non-`std`
//! row need the `matrix` feature, and stacks with parts cannot be measured
//! here, since they only run through trait objects (`benches/parts.rs` times
//! parts one at a time):
//!
//! ```text
//! cargo bench -p mal --bench stacks
//! MAL_STACKS='reader=nom,winnow env=*' cargo bench -p mal --bench stacks --features matrix
//! ```
//!
//! `cargo xtask bench --stacks <SPEC>` does this and records the run.

// `criterion_group!` expands to an undocumented public function.
#![allow(missing_docs)]

use criterion::{Criterion, criterion_group, criterion_main};
use mal::stack::{self, CoreRow, EnvRow, EvalRow, PrinterRow, ReaderRow, StackError, StackVisitor};
use mal_bench::corpus;
use mal_traits::Interpreter;

struct BenchStack<'a>(&'a mut Criterion);

impl StackVisitor for BenchStack<'_> {
    type Output = ();

    fn visit<R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow, C: CoreRow>(self) {
        let label = stack::label_of::<R, P, E, Ev, C>();
        mal_bench::stack(self.0, mal_bench::stack_group_id(&label), || {
            let mut mal = stack::build::<R, P, E, Ev, C>(&[]);
            for binding in corpus::BINDINGS {
                if let Err(e) = mal.rep(binding) {
                    panic!("stack {label}: corpus binding {binding} fails: {e}");
                }
            }
            mal
        });
    }
}

fn stacks(c: &mut Criterion) {
    let set = match stack::from_env() {
        Ok(set) => set.with_singles(),
        Err(e) => panic!("{e}"),
    };
    // Trait objects would be measured along with the rows, so only stacks
    // that are compiled as one piece qualify.
    if let Some(selection) = set.stacks().iter().find(|s| !stack::is_compiled(s)) {
        panic!(
            "MAL_STACKS: {}",
            StackError::NotCompiled(stack::label(selection))
        );
    }
    for selection in set.stacks() {
        if let Err(e) = stack::visit(selection, BenchStack(c)) {
            panic!("{}: {e}", stack::label(selection));
        }
    }
}

criterion_group!(benches, stacks);
criterion_main!(benches);

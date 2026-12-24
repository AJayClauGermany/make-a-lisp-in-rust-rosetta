//! Whole interpreters built from combinations of rows, or of the parts inside
//! one component.

use mal::stack::{
    self, CoreRow, EnvRow, EvalRow, PrinterRow, ReaderRow, StackError, StackSet, StackVisitor,
};
use mal_bench::{Harness, corpus};
use mal_traits::Interpreter;

struct BenchStack<'a, H> {
    harness: &'a mut H,
    label: String,
}

impl<H: Harness> StackVisitor for BenchStack<'_, H> {
    type Output = ();

    fn visit<R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow, C: CoreRow>(self) {
        let Self { harness, label } = self;
        mal_bench::stack(harness, mal_bench::stack_group_id(&label), || {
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

/// Which of the stacks this process measures: `MAL_SHARD=i/n` leaves all but
/// every nth, starting with the ith from zero, to other processes.
fn shard() -> (usize, usize) {
    let Ok(shard) = std::env::var("MAL_SHARD") else {
        return (0, 1);
    };
    shard
        .split_once('/')
        .and_then(|(i, n)| Some((i.parse().ok()?, n.parse().ok()?)))
        .filter(|(i, n)| i < n)
        .unwrap_or_else(|| panic!("MAL_SHARD: `{shard}` is not i/n with i < n"))
}

/// Every stack of `set`, the `std` stack, and the stack for each row and part
/// of `set` on its own.
///
/// # Panics
///
/// If this build has no monomorphised copy of one. Trait objects would be
/// measured along with the rows.
pub fn all(harness: &mut impl Harness, set: StackSet) {
    let set = set.with_singles();
    if let Some(selection) = set.stacks().iter().find(|s| !stack::is_compiled(s)) {
        panic!(
            "MAL_STACKS: {}",
            StackError::NotCompiled(stack::label(selection))
        );
    }
    let (first, step) = shard();
    for selection in set.stacks().iter().skip(first).step_by(step) {
        let label = stack::label(selection);
        let bench = BenchStack {
            harness: &mut *harness,
            label: label.clone(),
        };
        if let Err(e) = stack::visit(selection, bench) {
            panic!("{label}: {e}");
        }
    }
}

/// The stacks `MAL_STACKS` names, if it is set.
///
/// # Panics
///
/// If it is not a valid spec.
pub fn wanted() -> Option<StackSet> {
    std::env::var_os("MAL_STACKS")?;
    Some(stack::from_env().unwrap_or_else(|e| panic!("{e}")))
}

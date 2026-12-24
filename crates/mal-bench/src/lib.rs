//! Benchmark harness for the Make-a-Lisp rosetta comparison.
//!
//! One function per component trait, each generic over the implementation.
//! `crates/mal/benches/components.rs` calls them for every row listed in
//! `crates/mal/src/stack.rs`, with the row's type:
//!
//! ```ignore
//! mal_bench::reader(c, R::IMPLEMENTATION, R::default);
//! ```
//!
//! Every function records its measurements under the Criterion group
//! `<component>/<implementation>` (see [`GroupId`]) with one benchmark per
//! workload from [`corpus`], so the report generator in `xtask` can join the
//! numbers back to the [`Implementation`] metadata without any extra
//! bookkeeping. The corpus is fixed; the same inputs are used for every row
//! so the rows are comparable with each other and across runs.
//!
//! [`stack`] benchmarks a whole interpreter built from any combination of
//! rows, under the group `stack/<label>`.
//!
//! `crates/mal/benches/parts.rs` runs the same functions on the parts inside
//! the components, and [`call`] on the parts that are one function.
//!
//! The functions do not know what is being measured: they hand each workload
//! to a [`Harness`]. Criterion is one, for time; [`Allocations`] and
//! [`Instructions`] run the same workloads once each and count. [`scale`] has
//! the workloads that vary the input size.
//!
//! Line editors have no time benchmark: they are measured on binary size,
//! and their run time is dominated by the terminal.

pub mod corpus;
mod counting;
mod harness;
pub mod scale;

pub use counting::{ALLOCATIONS_HEADER, Allocations, INSTRUCTIONS_HEADER, Instructions, MEASURED};
/// The counting global allocator the [`Allocations`] harness reads. The bench
/// binary has to install it.
pub use dhat::Alloc as CountingAllocator;
pub use harness::{Harness, Input};

use std::convert::Infallible;
use std::hint::black_box;

use mal_traits::{
    CoreNamespace, Env, Evaluator, Implementation, Interpreter, LineEditor, PartImplementation,
    Printer, Reader, run_repl,
};

/// The Criterion group an implementation's benchmarks are recorded under:
/// `<component slug>/<name>` for a row, e.g. `reader/nom`, and
/// `<part slug>/<name>` for a part, e.g. `hasher/fnv`. No component and part
/// share a slug.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupId(String);

impl std::fmt::Display for GroupId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl GroupId {
    /// The group `<slot>/<name>`, for measurements of something that is
    /// neither a row nor a part.
    pub fn new(slot: &str, name: &str) -> Self {
        Self(format!("{slot}/{name}"))
    }
}

impl From<&Implementation> for GroupId {
    fn from(imp: &Implementation) -> Self {
        Self::new(imp.component.slug(), imp.name)
    }
}

impl From<&PartImplementation> for GroupId {
    fn from(imp: &PartImplementation) -> Self {
        Self::new(imp.part.slug(), imp.name)
    }
}

/// The group of the `std` stack compiled as one piece (`hiding/std`) and
/// with its rows behind trait objects (`hiding/hidden`): what running a
/// combination through `mal::dynamic` costs.
pub const HIDING: &str = "hiding";

/// Measure a [`Reader`]: `read_str` on every form in [`corpus::FORMS`].
///
/// `new` constructs a fresh reader; it is called once per workload, outside
/// the measured region, so readers may hold reusable buffers.
pub fn reader<R: Reader>(h: &mut impl Harness, id: impl Into<GroupId>, new: impl Fn() -> R) {
    let id = id.into();
    for form in corpus::FORMS {
        h.repeat(
            &id,
            &format!("read_str/{}", form.name),
            Some(Input::Bytes(form.source.len() as u64)),
            || {
                let reader = new();
                move || reader.read_str(black_box(form.source))
            },
        );
    }
}

/// Measure a [`Printer`]: `pr_str` of each named value, readably and raw.
///
/// Values are supplied by the caller because their type belongs to the
/// implementation; typically they are the [`corpus::FORMS`] parsed with the
/// matching reader.
pub fn printer<P>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    printer: &P,
    values: &[(&str, P::Value)],
) where
    P: Printer,
{
    let id = id.into();
    for (name, value) in values {
        for (function, readably) in [("pr_str-readably", true), ("pr_str-raw", false)] {
            h.repeat(&id, &format!("{function}/{name}"), None, || {
                let mut out = String::new();
                move || {
                    out.clear();
                    printer.pr_str_into(black_box(value), readably, &mut out);
                }
            });
        }
    }
}

/// Number of bindings used by the [`env()`] workloads.
pub const ENV_BINDINGS: usize = 64;
/// Number of nested scopes used by the [`env()`] outer-lookup workloads.
pub const ENV_DEPTH: usize = 8;

/// Measure an [`Env`]: binding, local lookup, lookup through outer scopes
/// and a lookup that misses every scope.
///
/// `new` constructs an empty top-level environment and `value` produces the
/// value to bind to the `i`th symbol.
pub fn env<E: Env>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    new: impl Fn() -> E,
    value: impl Fn(usize) -> E::Value,
) {
    let id = id.into();
    let symbols = &corpus::symbols(ENV_BINDINGS);
    let bind_all = |env: &E| {
        for (i, symbol) in symbols.iter().enumerate() {
            env.set(symbol, value(i));
        }
    };
    let populated = || {
        let env = new();
        bind_all(&env);
        env
    };
    let nested = || {
        let mut env = populated();
        for _ in 0..ENV_DEPTH {
            env = env.child();
        }
        env
    };

    h.batched(&id, &format!("set/{ENV_BINDINGS}"), None, || {
        (&new, |env: E| {
            bind_all(&env);
            env
        })
    });
    h.repeat(&id, &format!("get-local/{ENV_BINDINGS}"), None, || {
        let env = populated();
        move || {
            for symbol in symbols {
                black_box(env.get(black_box(symbol)));
            }
        }
    });
    h.repeat(&id, &format!("get-outer/{ENV_DEPTH}"), None, || {
        let env = nested();
        move || {
            for symbol in symbols {
                black_box(env.get(black_box(symbol)));
            }
        }
    });
    h.repeat(&id, &format!("get-miss/{ENV_DEPTH}"), None, || {
        let env = nested();
        move || env.get(black_box("unbound-symbol"))
    });
    h.repeat(&id, "child", None, || {
        let env = populated();
        move || env.child()
    });
}

/// Measure an [`Evaluator`]: `eval` of each named form in a fresh
/// evaluator and top-level environment.
///
/// `setup` builds the evaluator and the environment the forms run in (with
/// the core namespace installed, if the forms need it); it runs once per
/// workload, outside the measured region. The form is cloned outside the
/// measured region too, since `eval` takes it by value.
pub fn evaluator<Ev>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    setup: impl Fn() -> (Ev, Ev::Env),
    forms: &[(&str, Ev::Value)],
) where
    Ev: Evaluator,
    Ev::Value: Clone,
{
    let id = id.into();
    for (name, form) in forms {
        h.batched(&id, &format!("eval/{name}"), None, || {
            let (evaluator, env) = setup();
            (|| form.clone(), move |ast| evaluator.eval(ast, &env))
        });
    }
}

/// Measure a [`CoreNamespace`]: installing every built-in into a fresh
/// environment.
pub fn core_namespace<N: CoreNamespace>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    new: impl Fn() -> N,
    fresh_env: impl Fn() -> N::Env,
) {
    let namespace = &new();
    let symbols = namespace.symbols().len() as u64;
    h.batched(
        &id.into(),
        "install",
        Some(Input::Elements(symbols)),
        || {
            (&fresh_env, |env: N::Env| {
                namespace.install(&env);
                env
            })
        },
    );
}

/// Measure an [`Interpreter`]: `rep` on every form in [`corpus::FORMS`],
/// and one whole [`corpus::session`] driven through [`run_repl`] with an
/// in-memory line editor, which is what the mal test runner does.
///
/// `new` must return an interpreter in which every form evaluates; an
/// evaluating interpreter gets that by running [`corpus::BINDINGS`] first.
///
/// # Panics
///
/// If `rep` fails on a form, checked once before measuring, so an error path
/// is never what gets measured.
pub fn interpreter<I: Interpreter>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    new: impl Fn() -> I,
) {
    let id = id.into();
    rep(h, &id, &new, corpus::FORMS);
    session(h, &id, &new);
}

/// The Criterion group of a stack benchmark: `stack/<label>`, where the
/// label names the stack's non-`std` rows (`reader=nom,env=fnv`) or is
/// `std`. Stacks are not one component's row, so they get a group of their
/// own that the report reads separately.
pub fn stack_group_id(label: &str) -> GroupId {
    GroupId::new("stack", label)
}

/// Measure a whole stack of rows: `rep` on every program in
/// [`corpus::PROGRAMS`] and one [`corpus::session`] through [`run_repl`].
///
/// This is where rows meet: reading, evaluating with the environment and
/// core rows, and printing, in one monomorphised interpreter, so the
/// numbers include whatever the compiler made of the combination. Comparing
/// a stack with the stacks that each swap in only one of its rows shows
/// whether the rows interact.
///
/// `new` must return an interpreter in which every program and session
/// form evaluates (run [`corpus::BINDINGS`] first).
///
/// # Panics
///
/// If `rep` fails on a program, checked once before measuring.
pub fn stack<I: Interpreter>(h: &mut impl Harness, id: impl Into<GroupId>, new: impl Fn() -> I) {
    let id = id.into();
    rep(h, &id, &new, corpus::PROGRAMS);
    session(h, &id, &new);
}

fn rep<I: Interpreter>(
    h: &mut impl Harness,
    id: &GroupId,
    new: &impl Fn() -> I,
    forms: &'static [corpus::Form],
) {
    for form in forms {
        h.repeat(
            id,
            &format!("rep/{}", form.name),
            Some(Input::Bytes(form.source.len() as u64)),
            || {
                let mut interpreter = new();
                if let Err(e) = interpreter.rep(form.source) {
                    panic!("{id}: `rep` fails on {}: {e}", form.name);
                }
                move || interpreter.rep(black_box(form.source))
            },
        );
    }
}

fn session<I: Interpreter>(h: &mut impl Harness, id: &GroupId, new: &impl Fn() -> I) {
    let input = Input::Bytes(corpus::session_bytes());
    h.repeat(id, "repl-session", Some(input), || {
        let mut interpreter = new();
        let mut out = Vec::new();
        move || {
            out.clear();
            let mut editor = ScriptedLineEditor::new(corpus::session());
            run_repl(&mut editor, &mut interpreter, &mut out)
        }
    });
}

/// Measure one call, for the parts that are a single small function.
/// `input_bytes` is the size of its input, if that means something.
pub fn call<T, F: FnMut() -> T>(
    h: &mut impl Harness,
    id: impl Into<GroupId>,
    workload: &str,
    input_bytes: Option<usize>,
    prepare: impl Fn() -> F,
) {
    let input = input_bytes.map(|bytes| Input::Bytes(bytes as u64));
    h.repeat(&id.into(), workload, input, prepare);
}

/// A [`LineEditor`] that replays a fixed list of lines and then reports end
/// of input. Lets [`run_repl`] be driven without a terminal.
#[derive(Debug, Clone)]
pub struct ScriptedLineEditor {
    lines: std::vec::IntoIter<&'static str>,
}

impl ScriptedLineEditor {
    /// Replay `lines` in order.
    pub fn new(lines: Vec<&'static str>) -> Self {
        Self {
            lines: lines.into_iter(),
        }
    }
}

impl LineEditor for ScriptedLineEditor {
    type Error = Infallible;

    fn read_line(&mut self, _prompt: &str) -> Result<Option<String>, Infallible> {
        Ok(self.lines.next().map(str::to_owned))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_traits::{Component, Step};

    #[test]
    fn group_id_is_component_slash_name() {
        let imp = Implementation {
            name: "nom",
            component: Component::Reader,
            crates: &[],
            highest_step: Step::ReadPrint,
            notes: "",
        };
        assert_eq!(GroupId::from(&imp), GroupId::new("reader", "nom"));
    }

    #[test]
    fn scripted_editor_replays_then_ends() {
        let mut editor = ScriptedLineEditor::new(vec!["a", "b"]);
        assert_eq!(editor.read_line("> ").unwrap().as_deref(), Some("a"));
        assert_eq!(editor.read_line("> ").unwrap().as_deref(), Some("b"));
        assert_eq!(editor.read_line("> ").unwrap(), None);
    }
}

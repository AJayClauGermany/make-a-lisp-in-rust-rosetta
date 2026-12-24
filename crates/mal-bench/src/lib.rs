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
//! Line editors have no time benchmark: they are measured on binary size,
//! and their run time is dominated by the terminal.

pub mod corpus;

use std::convert::Infallible;
use std::hint::black_box;

use criterion::{BatchSize, BenchmarkId, Criterion, Throughput};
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

/// Benchmark a [`Reader`]: `read_str` on every form in [`corpus::FORMS`].
///
/// `new` constructs a fresh reader; it is called once per workload, outside
/// the timed region, so readers may hold reusable buffers.
pub fn reader<R, F>(c: &mut Criterion, id: impl Into<GroupId>, mut new: F)
where
    R: Reader,
    F: FnMut() -> R,
{
    let mut group = c.benchmark_group(id.into().0);
    for form in corpus::FORMS {
        group.throughput(Throughput::Bytes(form.source.len() as u64));
        group.bench_function(BenchmarkId::new("read_str", form.name), |b| {
            let reader = new();
            b.iter(|| reader.read_str(black_box(form.source)));
        });
    }
    group.finish();
}

/// Benchmark a [`Printer`]: `pr_str` of each named value, readably and raw.
///
/// Values are supplied by the caller because their type belongs to the
/// implementation; typically they are the [`corpus::FORMS`] parsed with the
/// matching reader.
pub fn printer<P>(
    c: &mut Criterion,
    id: impl Into<GroupId>,
    printer: &P,
    values: &[(&str, P::Value)],
) where
    P: Printer,
{
    let mut group = c.benchmark_group(id.into().0);
    for (name, value) in values {
        group.bench_function(BenchmarkId::new("pr_str-readably", name), |b| {
            let mut out = String::new();
            b.iter(|| {
                out.clear();
                printer.pr_str_into(black_box(value), true, &mut out);
            });
        });
        group.bench_function(BenchmarkId::new("pr_str-raw", name), |b| {
            let mut out = String::new();
            b.iter(|| {
                out.clear();
                printer.pr_str_into(black_box(value), false, &mut out);
            });
        });
    }
    group.finish();
}

/// Number of bindings used by the [`env()`] workloads.
pub const ENV_BINDINGS: usize = 64;
/// Number of nested scopes used by the [`env()`] outer-lookup workloads.
pub const ENV_DEPTH: usize = 8;

/// Benchmark an [`Env`]: binding, local lookup, lookup through outer scopes
/// and a lookup that misses every scope.
///
/// `new` constructs an empty top-level environment and `value` produces the
/// value to bind to the `i`th symbol.
pub fn env<E, N, V>(c: &mut Criterion, id: impl Into<GroupId>, mut new: N, mut value: V)
where
    E: Env,
    N: FnMut() -> E,
    V: FnMut(usize) -> E::Value,
{
    let symbols = corpus::symbols(ENV_BINDINGS);
    let mut group = c.benchmark_group(id.into().0);

    group.bench_function(BenchmarkId::new("set", ENV_BINDINGS), |b| {
        b.iter_batched(
            &mut new,
            |env| {
                for (i, symbol) in symbols.iter().enumerate() {
                    env.set(symbol, value(i));
                }
                env
            },
            BatchSize::SmallInput,
        );
    });

    let populated = new();
    for (i, symbol) in symbols.iter().enumerate() {
        populated.set(symbol, value(i));
    }
    group.bench_function(BenchmarkId::new("get-local", ENV_BINDINGS), |b| {
        b.iter(|| {
            for symbol in &symbols {
                black_box(populated.get(black_box(symbol)));
            }
        });
    });

    let mut inner = populated.clone();
    for _ in 0..ENV_DEPTH {
        inner = inner.child();
    }
    group.bench_function(BenchmarkId::new("get-outer", ENV_DEPTH), |b| {
        b.iter(|| {
            for symbol in &symbols {
                black_box(inner.get(black_box(symbol)));
            }
        });
    });
    group.bench_function(BenchmarkId::new("get-miss", ENV_DEPTH), |b| {
        b.iter(|| black_box(inner.get(black_box("unbound-symbol"))));
    });
    group.bench_function("child", |b| {
        b.iter(|| black_box(populated.child()));
    });

    group.finish();
}

/// Benchmark an [`Evaluator`]: `eval` of each named form in a fresh
/// evaluator and top-level environment.
///
/// `setup` builds the evaluator and the environment the forms run in (with
/// the core namespace installed, if the forms need it); it runs once per
/// workload, outside the timed region. The form is cloned outside the timed
/// region too, since `eval` takes it by value.
pub fn evaluator<Ev, S>(
    c: &mut Criterion,
    id: impl Into<GroupId>,
    mut setup: S,
    forms: &[(&str, Ev::Value)],
) where
    Ev: Evaluator,
    Ev::Value: Clone,
    S: FnMut() -> (Ev, Ev::Env),
{
    let mut group = c.benchmark_group(id.into().0);
    for (name, form) in forms {
        group.bench_function(BenchmarkId::new("eval", name), |b| {
            let (evaluator, env) = setup();
            b.iter_batched(
                || form.clone(),
                |ast| evaluator.eval(ast, &env),
                BatchSize::SmallInput,
            );
        });
    }
    group.finish();
}

/// Benchmark a [`CoreNamespace`]: installing every built-in into a fresh
/// environment.
pub fn core_namespace<N, F, G>(
    c: &mut Criterion,
    id: impl Into<GroupId>,
    mut new: F,
    mut fresh_env: G,
) where
    N: CoreNamespace,
    F: FnMut() -> N,
    G: FnMut() -> N::Env,
{
    let mut group = c.benchmark_group(id.into().0);
    let namespace = new();
    group.throughput(Throughput::Elements(namespace.symbols().len() as u64));
    group.bench_function("install", |b| {
        b.iter_batched(
            &mut fresh_env,
            |env| {
                namespace.install(&env);
                env
            },
            BatchSize::SmallInput,
        );
    });
    group.finish();
}

/// Benchmark an [`Interpreter`]: `rep` on every form in [`corpus::FORMS`],
/// and one whole [`corpus::session`] driven through [`run_repl`] with an
/// in-memory line editor, which is what the mal test runner does.
///
/// `new` must return an interpreter in which every form evaluates; an
/// evaluating interpreter gets that by running [`corpus::BINDINGS`] first.
///
/// # Panics
///
/// If `rep` fails on a form, checked once before timing, so an error path is
/// never what gets measured.
pub fn interpreter<I, F>(c: &mut Criterion, id: impl Into<GroupId>, mut new: F)
where
    I: Interpreter,
    F: FnMut() -> I,
{
    let GroupId(id) = id.into();
    let mut group = c.benchmark_group(&id);
    for form in corpus::FORMS {
        group.throughput(Throughput::Bytes(form.source.len() as u64));
        group.bench_function(BenchmarkId::new("rep", form.name), |b| {
            let mut interpreter = new();
            if let Err(e) = interpreter.rep(form.source) {
                panic!("{id}: `rep` fails on {}: {e}", form.name);
            }
            b.iter(|| interpreter.rep(black_box(form.source)));
        });
    }

    group.throughput(Throughput::Bytes(corpus::session_bytes()));
    group.bench_function("repl-session", |b| {
        let mut interpreter = new();
        let mut out = Vec::new();
        b.iter(|| {
            out.clear();
            let mut editor = ScriptedLineEditor::new(corpus::session());
            run_repl(&mut editor, &mut interpreter, &mut out)
        });
    });
    group.finish();
}

/// The Criterion group of a stack benchmark: `stack/<label>`, where the
/// label names the stack's non-`std` rows (`reader=nom,env=fnv`) or is
/// `std`. Stacks are not one component's row, so they get a group of their
/// own that the report reads separately.
pub fn stack_group_id(label: &str) -> GroupId {
    GroupId::new("stack", label)
}

/// Benchmark a whole stack of rows: `rep` on every program in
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
/// If `rep` fails on a program, checked once before timing.
pub fn stack<I, F>(c: &mut Criterion, id: impl Into<GroupId>, mut new: F)
where
    I: Interpreter,
    F: FnMut() -> I,
{
    let GroupId(id) = id.into();
    let mut group = c.benchmark_group(&id);
    for program in corpus::PROGRAMS {
        group.throughput(Throughput::Bytes(program.source.len() as u64));
        group.bench_function(BenchmarkId::new("rep", program.name), |b| {
            let mut interpreter = new();
            if let Err(e) = interpreter.rep(program.source) {
                panic!("{id}: `rep` fails on {}: {e}", program.name);
            }
            b.iter(|| interpreter.rep(black_box(program.source)));
        });
    }
    group.throughput(Throughput::Bytes(corpus::session_bytes()));
    group.bench_function("repl-session", |b| {
        let mut interpreter = new();
        let mut out = Vec::new();
        b.iter(|| {
            out.clear();
            let mut editor = ScriptedLineEditor::new(corpus::session());
            run_repl(&mut editor, &mut interpreter, &mut out)
        });
    });
    group.finish();
}

/// Benchmark one call, for the parts that are a single small function.
/// `input_bytes` is the size of its input, if that means something.
pub fn call<T>(
    c: &mut Criterion,
    id: impl Into<GroupId>,
    workload: &str,
    input_bytes: Option<usize>,
    mut f: impl FnMut() -> T,
) {
    let mut group = c.benchmark_group(id.into().0);
    if let Some(bytes) = input_bytes {
        group.throughput(Throughput::Bytes(bytes as u64));
    }
    group.bench_function(workload, |b| b.iter(&mut f));
    group.finish();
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

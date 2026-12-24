//! The component workloads: every row of every component listed in
//! `mal::stack`, on the shared inputs in `mal_bench::corpus`, with `std` rows for
//! anything else it needs. A new row is measured as soon as it is listed
//! there. Whole stacks are in `benches/stacks.rs`.
//!
//! Line editors are not here; see `mal_bench` for why.

use std::rc::Rc;

use mal::baseline;
use mal::stack::{
    self, CoreRow, EnvRow, EvalRow, PickCore, PickEnv, PickEval, PickPrinter, PickReader,
    PrinterRow, ReaderRow, StdCoreRow, StdEnv, StdPrinter, StdReader,
};
use mal_bench::Harness;
use mal_bench::corpus::{self, Form};
use mal_parts::Host;
use mal_traits::{CoreNamespace, Interpreter, ReadOutcome, Reader, Step};
use mal_types::Value;

use eval_std::StdEvaluator;

/// Measure every row.
pub fn all(h: &mut impl Harness) {
    readers(h);
    printers(h);
    envs(h);
    evaluators(h);
    cores(h);
}

/// `forms` read with the `std` reader, for the components that take values.
fn parse(forms: &[Form]) -> Vec<(&'static str, Value)> {
    forms
        .iter()
        .map(|form| match StdReader.read_str(form.source) {
            Ok(ReadOutcome::Form(value)) => (form.name, value),
            other => panic!("corpus form {} does not read: {other:?}", form.name),
        })
        .collect()
}

/// The `std` evaluator and an environment of type `E` with the `std` core
/// namespace installed: what the environment rows run programs in.
fn setup<E: EnvRow>() -> (StdEvaluator<E>, E) {
    let env = E::default();
    std_core::<E, StdCoreRow>().install(&env);
    (StdEvaluator::new(), env)
}

struct BenchReader<'a, H>(&'a mut H);

impl<H: Harness> PickReader for BenchReader<'_, H> {
    type Output = ();
    fn reader<R: ReaderRow>(self) {
        mal_bench::reader(self.0, R::IMPLEMENTATION, R::default);
    }
}

fn readers(h: &mut impl Harness) {
    for imp in stack::READERS {
        // The corpus is mal syntax; a row that cannot read mal (lexpr) would
        // only time its error path.
        if imp.supports(Step::ReadPrint) {
            stack::pick_reader(imp.name, BenchReader(h));
        }
    }
}

struct BenchPrinter<'a, H> {
    h: &'a mut H,
    values: &'a [(&'static str, Value)],
}

impl<H: Harness> PickPrinter for BenchPrinter<'_, H> {
    type Output = ();
    fn printer<P: PrinterRow>(self) {
        mal_bench::printer(self.h, P::IMPLEMENTATION, &P::default(), self.values);
    }
}

fn printers(h: &mut impl Harness) {
    let values = parse(corpus::FORMS);
    for imp in stack::PRINTERS {
        stack::pick_printer(imp.name, BenchPrinter { h, values: &values });
    }
}

struct BenchEnv<'a, H> {
    h: &'a mut H,
    programs: &'a [(&'static str, Value)],
}

impl<H: Harness> PickEnv for BenchEnv<'_, H> {
    type Output = ();
    fn env<E: EnvRow>(self) {
        #[allow(clippy::cast_possible_wrap)] // Indices are below ENV_BINDINGS.
        let value = |i: usize| Value::Int(i as i64);
        // Each row twice: the trait methods on their own, then the `std`
        // evaluator running whole programs on that environment.
        mal_bench::env(self.h, E::IMPLEMENTATION, E::default, value);
        mal_bench::evaluator(self.h, E::IMPLEMENTATION, setup::<E>, self.programs);
    }
}

fn envs(h: &mut impl Harness) {
    let programs = parse(corpus::PROGRAMS);
    for imp in stack::ENVS {
        stack::pick_env(
            imp.name,
            BenchEnv {
                h,
                programs: &programs,
            },
        );
    }
}

/// Core row `C` for environment `E`, over `std` for everything else.
fn std_core<E: EnvRow, C: CoreRow>() -> C::For<E, StdReader, StdPrinter> {
    C::new(StdPrinter, Rc::new(StdReader), Host::default())
}

struct BenchEval<'a, H> {
    h: &'a mut H,
    programs: &'a [(&'static str, Value)],
}

impl<H: Harness> PickEval for BenchEval<'_, H> {
    type Output = ();
    fn eval<Ev: EvalRow>(self) {
        // The programs on the `std` environment with the `std` core.
        mal_bench::evaluator(
            self.h,
            Ev::IMPLEMENTATION,
            || {
                let env = StdEnv::default();
                std_core::<StdEnv, StdCoreRow>().install(&env);
                (Ev::For::<StdEnv>::default(), env)
            },
            self.programs,
        );
        // The whole stack with this evaluator, read-eval-print, as the REPL
        // runs it, with the corpus's free symbols bound so every form
        // evaluates.
        mal_bench::interpreter(self.h, Ev::IMPLEMENTATION, || {
            let mut mal = stack::build::<StdReader, StdPrinter, StdEnv, Ev, StdCoreRow>(&[]);
            for binding in corpus::BINDINGS {
                if let Err(e) = mal.rep(binding) {
                    panic!("corpus binding {binding} fails: {e}");
                }
            }
            mal
        });
    }
}

fn evaluators(h: &mut impl Harness) {
    mal_bench::interpreter(h, &baseline::ECHO, || baseline::EchoInterpreter);
    let programs = parse(corpus::PROGRAMS);
    for imp in stack::EVALS {
        stack::pick_eval(
            imp.name,
            BenchEval {
                h,
                programs: &programs,
            },
        );
    }
}

struct BenchCore<'a, H>(&'a mut H);

impl<H: Harness> PickCore for BenchCore<'_, H> {
    type Output = ();
    fn core<C: CoreRow>(self) {
        mal_bench::core_namespace(
            self.0,
            C::IMPLEMENTATION,
            std_core::<StdEnv, C>,
            StdEnv::new,
        );
    }
}

fn cores(h: &mut impl Harness) {
    for imp in stack::CORES {
        stack::pick_core(imp.name, BenchCore(h));
    }
}

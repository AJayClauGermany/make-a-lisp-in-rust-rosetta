//! The part workloads: what each part does to the component it is inside.
//!
//! Every implementation listed in `mal::parts` is measured under the group
//! `<part>/<name>`, plugged into its component's `parts` row with every other
//! part left at `std`, so the only thing that differs between two groups of
//! a part is that part. Lexers run the reader's workloads; symbols, scope maps
//! and hashers the environment's; stack guards and observers the evaluation
//! programs. The parts that are one small function are called directly.
//!
//! The types are concrete, as for rows, except for the parts whose work makes
//! an indirect call disappear (rendering an error, opening a file); clocks
//! all pay the same one. Consoles are not here: that would be the terminal.
//!
//! `hiding/*` is the odd one out: the `std` stack as one piece and behind
//! trait objects, i.e. what `mal::dynamic` costs.

use std::hint::black_box;
use std::rc::Rc;

use mal::dynamic;
use mal::parts::{
    self, PickEscape, PickGuard, PickHasher, PickIntFormat, PickLexer, PickScopeMap, PickSymbols,
};
use mal::select::Selection;
use mal::stack::{self, StdCoreRow, StdEnv, StdEvalRow, StdPrinter, StdReader};
use mal_bench::corpus::{self, Form};
use mal_bench::{GroupId, Harness};
use mal_parts::{
    DebugEval, Host, NoGuard, NoObserver, OwnedSymbols, PartsEnv, PartsReader, SharedBuilder,
    SipHasher, StdConsole, StdScope,
};
use mal_traits::parts::{
    Escape, HasherPart, IntFormat, Lexer, Observer, ScopeMapPart, StackGuard, Symbols,
};
use mal_traits::{
    CoreNamespace, Env, Interpreter, Part, PartImplementation, PartRow, ReadOutcome, Reader,
};
use mal_types::Value;

use core_std::StdCore;
use eval_std::StdEvaluator;

/// Measure every part.
pub fn all(h: &mut impl Harness) {
    picked(h);
    functions(h);
    hiding(h);
}

type Programs = [(&'static str, Value)];

/// The evaluation programs, read with the `std` reader.
fn programs() -> Vec<(&'static str, Value)> {
    let read = |form: &Form| match StdReader.read_str(form.source) {
        Ok(ReadOutcome::Form(value)) => (form.name, value),
        other => panic!("corpus form {} does not read: {other:?}", form.name),
    };
    corpus::PROGRAMS.iter().map(read).collect()
}

/// An environment with the `std` core namespace installed.
fn with_core<E: Env<Value = Value> + Default + 'static>() -> E {
    let env = E::default();
    StdCore::new(StdPrinter, Rc::new(StdReader), Host::default()).install(&env);
    env
}

/// The part being timed, and what it is timed with.
struct Bench<'a, H> {
    h: &'a mut H,
    part: &'static PartImplementation,
    programs: &'a Programs,
}

impl<H: Harness> Bench<'_, H> {
    /// What the environment rows are timed on.
    fn env<E: Env<Value = Value> + Default + 'static>(self) {
        #[allow(clippy::cast_possible_wrap)] // Indices are below ENV_BINDINGS.
        let value = |i: usize| Value::Int(i as i64);
        mal_bench::env(self.h, self.part, E::default, value);
        let setup = || (StdEvaluator::new(), with_core::<E>());
        mal_bench::evaluator(self.h, self.part, setup, self.programs);
    }

    /// The evaluation programs on the `std` environment.
    fn evaluator<G, O>(self, guard: &G, observer: &O)
    where
        G: StackGuard + 'static,
        O: Observer<StdEnv> + 'static,
    {
        let setup = || {
            let evaluator = StdEvaluator::with_parts(guard.clone(), observer.clone());
            (evaluator, with_core::<StdEnv>())
        };
        mal_bench::evaluator(self.h, self.part, setup, self.programs);
    }
}

impl<X: Harness> PickLexer for Bench<'_, X> {
    type Output = ();
    fn lexer<T: Lexer + Default + 'static>(self) {
        mal_bench::reader(self.h, self.part, || {
            PartsReader::new(T::default(), SharedBuilder)
        });
    }
}

impl<X: Harness> PickIntFormat for Bench<'_, X> {
    type Output = ();
    fn int_format<T: IntFormat + Default + Clone + 'static>(self) {
        let format = T::default();
        for (workload, i) in [("write_int/small", 42), ("write_int/large", i64::MIN)] {
            let format = &format;
            mal_bench::call(self.h, self.part, workload, None, || {
                let mut out = String::new();
                move || {
                    out.clear();
                    format.write_int(black_box(i), &mut out);
                    black_box(out.len())
                }
            });
        }
    }
}

impl<X: Harness> PickEscape for Bench<'_, X> {
    type Output = ();
    fn escape<T: Escape + Default + Clone + 'static>(self) {
        let escape = T::default();
        let plain = "a line of text with nothing to escape in it. ".repeat(20);
        let dense = "\"quoted\" and \\ and\n".repeat(40);
        for (workload, text) in [
            ("escape/short", "hello"),
            ("escape/plain", &plain),
            ("escape/dense", &dense),
        ] {
            let escape = &escape;
            mal_bench::call(self.h, self.part, workload, Some(text.len()), || {
                let mut out = String::new();
                move || {
                    out.clear();
                    escape.escape_into(black_box(text), &mut out);
                    black_box(out.len())
                }
            });
        }
    }
}

impl<X: Harness> PickSymbols for Bench<'_, X> {
    type Output = ();
    fn symbols<S: Symbols + 'static>(self) {
        self.env::<PartsEnv<Value, S, StdScope, SipHasher>>();
    }
}

impl<X: Harness> PickScopeMap for Bench<'_, X> {
    type Output = ();
    fn scope_map<M: ScopeMapPart>(self) {
        self.env::<PartsEnv<Value, OwnedSymbols, M, SipHasher>>();
    }
}

impl<X: Harness> PickHasher for Bench<'_, X> {
    type Output = ();
    fn hasher<H: HasherPart>(self) {
        self.env::<PartsEnv<Value, OwnedSymbols, StdScope, H>>();
    }
}

impl<X: Harness> PickGuard for Bench<'_, X> {
    type Output = ();
    fn guard<G: StackGuard + Default + 'static>(self) {
        self.evaluator(&G::default(), &NoObserver);
    }
}

fn picked(h: &mut impl Harness) {
    let programs = programs();
    for part in Part::ALL {
        for imp in parts::implementations(part) {
            let bench = Bench {
                h,
                part: imp,
                programs: &programs,
            };
            let done = match part {
                Part::Lexer => parts::pick_lexer(imp.name, bench),
                Part::IntFormat => parts::pick_int_format(imp.name, bench),
                Part::Escape => parts::pick_escape(imp.name, bench),
                Part::Symbols => parts::pick_symbols(imp.name, bench),
                Part::ScopeMap => parts::pick_scope_map(imp.name, bench),
                Part::Hasher => parts::pick_hasher(imp.name, bench),
                Part::StackGuard => parts::pick_guard(imp.name, bench),
                // Below, or not timed.
                _ => Some(()),
            };
            assert!(done.is_some(), "{part}/{} cannot be picked", imp.name);
        }
    }
    let programs = &programs;
    Bench {
        h,
        part: NoObserver::PART,
        programs,
    }
    .evaluator(&NoGuard, &NoObserver);
    // `DEBUG-EVAL` is not bound, so this is the price of asking.
    Bench {
        h,
        part: DebugEval::<(), ()>::PART,
        programs,
    }
    .evaluator(&NoGuard, &DebugEval::new(StdPrinter, StdConsole));
}

fn functions(h: &mut impl Harness) {
    let source = "(first [1 2)";
    let error = StdReader.read_str(source).expect_err("a stray `)`");
    for choice in parts::DIAGNOSTICS {
        let diagnostics = (choice.make)();
        mal_bench::call(h, choice.part, "render", None, || {
            || diagnostics.render(black_box(source), &error)
        });
    }

    for choice in parts::CLOCKS {
        let clock = (choice.make)();
        mal_bench::call(h, choice.part, "now_ms", None, || || clock.now_ms());
    }

    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/mal/tests/inc.mal");
    for choice in parts::FILES {
        let files = (choice.make)();
        mal_bench::call(h, choice.part, "read_to_string", None, || {
            || files.read_to_string(black_box(path))
        });
    }

    let ascii = "plain ASCII text, as most source code is. ".repeat(10);
    let mixed = "na\u{ef}ve cafe\u{301} \u{1F1E9}\u{1F1EA} \u{65E5}\u{672C}\u{8A9E}. ".repeat(10);
    for choice in parts::SEGMENTERS {
        let segmenter = (choice.make)();
        for (text, name) in [(&ascii, "ascii"), (&mixed, "mixed")] {
            let bytes = Some(text.len());
            mal_bench::call(h, choice.part, &format!("count/{name}"), bytes, || {
                || segmenter.count(black_box(text))
            });
            mal_bench::call(h, choice.part, &format!("segments/{name}"), bytes, || {
                || segmenter.segments(black_box(text)).len()
            });
        }
    }
}

fn hiding(h: &mut impl Harness) {
    fn bound<I: Interpreter>(mut mal: I) -> I {
        for binding in corpus::BINDINGS {
            if let Err(e) = mal.rep(binding) {
                panic!("corpus binding {binding} fails: {e}");
            }
        }
        mal
    }
    mal_bench::stack(h, GroupId::new(mal_bench::HIDING, "std"), || {
        bound(stack::build::<
            StdReader,
            StdPrinter,
            StdEnv,
            StdEvalRow,
            StdCoreRow,
        >(&[]))
    });
    mal_bench::stack(h, GroupId::new(mal_bench::HIDING, "hidden"), || {
        bound(dynamic::build(&Selection::default(), &[]).expect("std exists"))
    });
}

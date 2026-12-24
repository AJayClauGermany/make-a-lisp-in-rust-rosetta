//! Any stack, with its implementations hidden behind their traits.
//!
//! [`crate::stack`] compiles an interpreter per combination of rows, which is
//! the way to measure them. This module compiles *one*, [`DynMal`], over the
//! type-erased components of [`mal_traits::erased`], and fills it in at run
//! time. The interpreter cannot tell a `nom` reader from one put together
//! from a `logos` lexer and the shared builder, so any row goes with any
//! other row and with any part, in every build.

use std::rc::Rc;

use mal_parts::{Host, PartsPrinter, PartsReader, SharedBuilder};
use mal_traits::erased::{DynEnv, DynEvaluator, DynPrinter, DynReader, erase_reader};
use mal_traits::{Component, CoreNamespace, Part};
use mal_types::{MalError, Value};

use crate::interpreter::{Mal, ReadPrint};
use crate::parts;
use crate::select::Selection;
use crate::stack::{
    self, CoreRow, EnvRow, EvalRow, PickCore, PickEnv, PickEval, PickPrinter, PickReader,
    PrinterRow, ReaderRow, StackError,
};

/// The one interpreter type that runs every stack.
pub type DynMal = Mal<DynReader<Value>, DynPrinter<Value>, DynEvaluator<DynEnv<Value>, MalError>>;

const CHECKED: &str = "names are checked before anything is built";

/// Build the interpreter `selection` names, with `argv` as `*ARGV*`.
pub fn build(selection: &Selection, argv: &[String]) -> Result<DynMal, StackError> {
    let host = host(selection)?;
    build_with_host(selection, argv, host)
}

/// [`build`], reaching the outside through `host` instead of the parts
/// `selection` names for the core namespace: a test can pass a
/// [`mal_parts::MemoryConsole`] and look at what was printed.
///
/// # Panics
///
/// If the prelude fails to evaluate, as [`Mal::new`] does.
pub fn build_with_host(
    selection: &Selection,
    argv: &[String],
    host: Host,
) -> Result<DynMal, StackError> {
    stack::check(selection)?;
    let reader = Rc::new(reader(selection));
    let printer = printer(selection);
    let evaluator = evaluator(selection, &printer, &host);
    let core = stack::pick_core(
        selection.get(Component::Core),
        Core {
            reader: Rc::clone(&reader),
            printer: Rc::clone(&printer),
            host,
        },
    )
    .expect(CHECKED);
    let mal = Mal::new(reader, printer, evaluator, env(selection), &*core, argv);
    Ok(mal.with_diagnostics(part(parts::DIAGNOSTICS, selection, Part::Diagnostics)))
}

/// The step1 interpreter over the reader and printer `selection` names.
pub fn read_print(
    selection: &Selection,
) -> Result<ReadPrint<DynReader<Value>, DynPrinter<Value>>, StackError> {
    stack::check(selection)?;
    Ok(
        ReadPrint::new(reader(selection), printer(selection)).with_diagnostics(part(
            parts::DIAGNOSTICS,
            selection,
            Part::Diagnostics,
        )),
    )
}

/// The outside world made of the core parts `selection` names.
pub fn host(selection: &Selection) -> Result<Host, StackError> {
    stack::check(selection)?;
    Ok(Host {
        clock: part(parts::CLOCKS, selection, Part::Clock),
        files: part(parts::FILES, selection, Part::Files),
        segmenter: part(parts::SEGMENTERS, selection, Part::Segmenter),
        console: part(parts::CONSOLES, selection, Part::Console),
    })
}

fn part<T: ?Sized>(choices: &[parts::Choice<T>], selection: &Selection, part: Part) -> Rc<T> {
    parts::make(choices, selection.get(part)).expect(CHECKED)
}

fn reader(selection: &Selection) -> DynReader<Value> {
    struct Erase;
    impl PickReader for Erase {
        type Output = DynReader<Value>;
        fn reader<R: ReaderRow>(self) -> Self::Output {
            erase_reader(R::default())
        }
    }
    match selection.get(Component::Reader) {
        "parts" => erase_reader(PartsReader::new(
            part(parts::LEXERS, selection, Part::Lexer),
            SharedBuilder,
        )),
        row => stack::pick_reader(row, Erase).expect(CHECKED),
    }
}

fn printer(selection: &Selection) -> DynPrinter<Value> {
    struct Erase;
    impl PickPrinter for Erase {
        type Output = DynPrinter<Value>;
        fn printer<P: PrinterRow>(self) -> Self::Output {
            Rc::new(P::default())
        }
    }
    match selection.get(Component::Printer) {
        "parts" => Rc::new(PartsPrinter::new(
            part(parts::INT_FORMATS, selection, Part::IntFormat),
            part(parts::ESCAPES, selection, Part::Escape),
        )),
        row => stack::pick_printer(row, Erase).expect(CHECKED),
    }
}

fn env(selection: &Selection) -> DynEnv<Value> {
    struct Erase;
    impl PickEnv for Erase {
        type Output = DynEnv<Value>;
        fn env<E: EnvRow>(self) -> Self::Output {
            DynEnv::new(E::default())
        }
    }
    match selection.get(Component::Env) {
        "parts" => parts::env(
            selection.get(Part::Symbols),
            selection.get(Part::ScopeMap),
            selection.get(Part::Hasher),
        ),
        row => stack::pick_env(row, Erase),
    }
    .expect(CHECKED)
}

fn evaluator(
    selection: &Selection,
    printer: &DynPrinter<Value>,
    host: &Host,
) -> DynEvaluator<DynEnv<Value>, MalError> {
    struct Erase;
    impl PickEval for Erase {
        type Output = DynEvaluator<DynEnv<Value>, MalError>;
        fn eval<Ev: EvalRow>(self) -> Self::Output {
            Rc::new(Ev::For::<DynEnv<Value>>::default())
        }
    }
    match selection.get(Component::Evaluator) {
        "std" => parts::evaluator(
            selection.get(Part::StackGuard),
            selection.get(Part::Observer),
            Rc::clone(printer),
            Rc::clone(&host.console),
        ),
        row => stack::pick_eval(row, Erase),
    }
    .expect(CHECKED)
}

/// Makes the core namespace over the hidden reader and printer.
struct Core {
    reader: Rc<DynReader<Value>>,
    printer: DynPrinter<Value>,
    host: Host,
}

impl PickCore for Core {
    type Output = Box<dyn CoreNamespace<Env = DynEnv<Value>>>;
    fn core<C: CoreRow>(self) -> Self::Output {
        Box::new(C::new(self.printer, self.reader, self.host))
    }
}

//! Stacks: any combination of rows wired into one interpreter.
//!
//! A *stack* is one reader, printer, environment, evaluator and core row
//! assembled into a [`Mal`] interpreter. Every row is generic code, so every
//! stack is its own monomorphised copy of the interpreter, and the compiler
//! optimises each combination as a whole: a reader can be inlined into the
//! `read-string` built-in, an environment into the evaluator's lookup loop.
//! That is what makes combinations worth measuring: two rows can do better
//! (or worse) together than their separate results predict.
//!
//! This module is the single list of rows the interpreter can be built from
//! ([`READERS`], [`PRINTERS`], [`ENVS`], [`EVALS`], [`CORES`]); the registry,
//! the `mal` binary's flags, the benchmarks and the consistency tests all
//! read it. Adding a row means adding its type to one list below. The parts
//! inside a row are listed the same way in [`crate::parts`].
//!
//! Choosing rows at run time goes through visitors: [`visit`] turns a
//! [`Selection`] (names) into a call of [`StackVisitor::visit`] with the
//! matching types. By default only the stacks with at most one non-`std` row
//! are compiled this way, so the number of copies grows with the sum of the
//! rows. The `matrix` cargo feature compiles every combination instead (the
//! product of the rows), which is slow to build and only needed to benchmark
//! combinations. To merely *run* one, [`crate::dynamic`] hides the rows and
//! parts behind their traits and needs a single copy; see the stacks page of
//! the documentation.

use std::fmt;
use std::rc::Rc;

use mal_parts::Host;
use mal_traits::{
    Component, CoreNamespace, Env, Evaluator, Implementation, Part, Printer, Reader, Row, Step,
};
use mal_types::{MalError, Value};

use crate::interpreter::Mal;
use crate::select::{Selection, Slot};
use crate::{pairwise, parts};

/// The components a stack is made of: every component but the line editor,
/// which drives an interpreter rather than being part of one.
pub const COMPONENTS: [Component; 5] = [
    Component::Reader,
    Component::Printer,
    Component::Env,
    Component::Evaluator,
    Component::Core,
];

/// A reader row that can be part of a stack.
pub trait ReaderRow: Reader<Value = Value> + Row + Default + 'static {}
impl<T: Reader<Value = Value> + Row + Default + 'static> ReaderRow for T {}

/// A printer row that can be part of a stack. `Clone`, because the core
/// namespace keeps its own copy for `pr-str` and friends.
pub trait PrinterRow: Printer<Value = Value> + Row + Default + Clone + 'static {}
impl<T: Printer<Value = Value> + Row + Default + Clone + 'static> PrinterRow for T {}

/// An environment row that can be part of a stack.
pub trait EnvRow: Env<Value = Value> + Row + Default + 'static {}
impl<T: Env<Value = Value> + Row + Default + 'static> EnvRow for T {}

/// An evaluator row. Evaluators are generic over the environment they bind
/// symbols in, so the row is a *family* of evaluator types, one per
/// environment; [`For`](Self::For) picks the member. The bound is the trait
/// rather than [`EnvRow`], so that an environment with its row hidden
/// ([`mal_traits::erased::DynEnv`]) will do.
pub trait EvalRow: 'static {
    /// The row's table entry.
    const IMPLEMENTATION: &'static Implementation;
    /// The evaluator for environment `E`.
    type For<E: Env<Value = Value> + 'static>: Evaluator<Value = Value, Env = E, Error = MalError>
        + Clone
        + Default
        + 'static;
}

/// A core-namespace row. Like evaluators, core namespaces are generic over
/// what they call (the environment they install into, the reader behind
/// `read-string`, the printer behind `pr-str`), so the row is a family.
pub trait CoreRow: 'static {
    /// The row's table entry.
    const IMPLEMENTATION: &'static Implementation;
    /// The namespace over environment `E`, reader `R` and printer `P`.
    type For<E, R, P>: CoreNamespace<Env = E> + 'static
    where
        E: Env<Value = Value> + 'static,
        R: Reader<Value = Value> + 'static,
        P: Printer<Value = Value> + Clone + 'static;
    /// A namespace that prints with `printer`, reads with `reader` and
    /// reaches the outside through `host`.
    fn new<E, R, P>(printer: P, reader: Rc<R>, host: Host) -> Self::For<E, R, P>
    where
        E: Env<Value = Value> + 'static,
        R: Reader<Value = Value> + 'static,
        P: Printer<Value = Value> + Clone + 'static;
}

/// The `std` evaluator row, [`eval_std::StdEvaluator`], as a family.
#[derive(Debug, Clone, Copy)]
pub enum StdEvalRow {}

impl EvalRow for StdEvalRow {
    const IMPLEMENTATION: &'static Implementation = &eval_std::IMPLEMENTATION;
    type For<E: Env<Value = Value> + 'static> = eval_std::StdEvaluator<E>;
}

/// The `std` core row, [`core_std::StdCore`], as a family.
#[derive(Debug, Clone, Copy)]
pub enum StdCoreRow {}

impl CoreRow for StdCoreRow {
    const IMPLEMENTATION: &'static Implementation = &core_std::IMPLEMENTATION;
    type For<E, R, P>
        = core_std::StdCore<E, R, P>
    where
        E: Env<Value = Value> + 'static,
        R: Reader<Value = Value> + 'static,
        P: Printer<Value = Value> + Clone + 'static;
    fn new<E, R, P>(printer: P, reader: Rc<R>, host: Host) -> Self::For<E, R, P>
    where
        E: Env<Value = Value> + 'static,
        R: Reader<Value = Value> + 'static,
        P: Printer<Value = Value> + Clone + 'static,
    {
        core_std::StdCore::new(printer, reader, host)
    }
}

// The `std` row of each component: the baseline every stack is compared with.
pub use printer_std::StdPrinter;
pub use reader_std::StdReader;
/// The `std` environment row over the shared value type.
pub type StdEnv = env_std::StdEnv<Value>;

/// The interpreter a stack of rows builds.
pub type StackInterpreter<R, P, E, Ev> = Mal<R, P, <Ev as EvalRow>::For<E>>;

/// Build the interpreter for one stack, with `argv` as `*ARGV*`.
///
/// The result is a concrete type, not a trait object, so a caller that
/// names the rows statically (a benchmark) gets the fully monomorphised
/// interpreter.
pub fn build<R, P, E, Ev, C>(argv: &[String]) -> StackInterpreter<R, P, E, Ev>
where
    R: ReaderRow,
    P: PrinterRow,
    E: EnvRow,
    Ev: EvalRow,
    C: CoreRow,
{
    let printer = P::default();
    let reader = Rc::new(R::default());
    let core = C::new::<E, R, P>(printer.clone(), Rc::clone(&reader), Host::default());
    Mal::new(
        reader,
        printer,
        Ev::For::<E>::default(),
        E::default(),
        &core,
        argv,
    )
}

// ---------------------------------------------------------------------------
// The row lists. One entry per row; everything else reads these.
// ---------------------------------------------------------------------------

/// Defines, for one component, the list of its rows' table entries and a
/// function that calls a visitor with the row type of a given name.
macro_rules! rows {
    (
        $(#[$list_doc:meta])* $list:ident,
        $(#[$pick_doc:meta])* $pick:ident($visitor:ident :: $method:ident),
        $types:ident,
        $row_trait:ident,
        [$($ty:ty),+ $(,)?]
    ) => {
        $(#[$list_doc])*
        pub const $list: &[&Implementation] = &[$(<$ty as $row_trait>::IMPLEMENTATION),+];

        const $types: &[&str] = &[$(stringify!($ty)),+];

        $(#[$pick_doc])*
        pub fn $pick<V: $visitor>(name: &str, visitor: V) -> Option<V::Output> {
            $(
                if name == <$ty as $row_trait>::IMPLEMENTATION.name {
                    return Some(visitor.$method::<$ty>());
                }
            )+
            None
        }
    };
}

/// Something to do with a reader row chosen by name; see [`pick_reader`].
pub trait PickReader {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen row's type.
    fn reader<R: ReaderRow>(self) -> Self::Output;
}

/// Something to do with a printer row chosen by name; see [`pick_printer`].
pub trait PickPrinter {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen row's type.
    fn printer<P: PrinterRow>(self) -> Self::Output;
}

/// Something to do with an environment row chosen by name; see [`pick_env`].
pub trait PickEnv {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen row's type.
    fn env<E: EnvRow>(self) -> Self::Output;
}

/// Something to do with an evaluator row chosen by name; see [`pick_eval`].
pub trait PickEval {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen row's family.
    fn eval<Ev: EvalRow>(self) -> Self::Output;
}

/// Something to do with a core row chosen by name; see [`pick_core`].
pub trait PickCore {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen row's family.
    fn core<C: CoreRow>(self) -> Self::Output;
}

rows!(
    /// Every reader row, `std` first.
    READERS,
    /// Call `visitor` with the reader row called `name`, if there is one.
    pick_reader(PickReader::reader),
    READER_TYPES,
    Row,
    [
        reader_std::StdReader,
        reader_nom::NomReader,
        reader_winnow::WinnowReader,
        reader_chumsky::ChumskyReader,
        reader_pest::PestReader,
        reader_peg::PegReader,
        reader_lalrpop::LalrpopReader,
        reader_logos::LogosReader,
        reader_regex::RegexReader,
        reader_stacker::StackerReader,
        reader_combine::CombineReader,
        reader_lexpr::LexprReader,
        mal_parts::PartsReader,
    ]
);

rows!(
    /// Every printer row, `std` first.
    PRINTERS,
    /// Call `visitor` with the printer row called `name`, if there is one.
    pick_printer(PickPrinter::printer),
    PRINTER_TYPES,
    Row,
    [
        printer_std::StdPrinter,
        printer_itoa::ItoaPrinter,
        printer_memchr::MemchrPrinter,
        printer_ufmt::UfmtPrinter,
        printer_pretty::PrettyPrinter,
        printer_lexical::LexicalPrinter,
        mal_parts::PartsPrinter,
    ]
);

rows!(
    /// Every environment row, `std` first.
    ENVS,
    /// Call `visitor` with the environment row called `name`, if there is one.
    pick_env(PickEnv::env),
    ENV_TYPES,
    Row,
    [
        env_std::StdEnv<Value>,
        env_hashbrown::HashbrownEnv<Value>,
        env_indexmap::IndexMapEnv<Value>,
        env_rustc_hash::FxEnv<Value>,
        env_ahash::AHashEnv<Value>,
        env_foldhash::FoldHashEnv<Value>,
        env_imbl::ImblEnv<Value>,
        env_rpds::RpdsEnv<Value>,
        env_fnv::FnvEnv<Value>,
        env_smallvec::SmallVecEnv<Value>,
        env_lasso::LassoEnv<Value>,
        env_slotmap::SlotMapEnv<Value>,
        env_rapidhash::RapidHashEnv<Value>,
        mal_parts::PartsEnv<Value>,
    ]
);

rows!(
    /// Every evaluator row that can be part of a stack, `std` first. The
    /// `echo` evaluator is not one: it evaluates nothing, so it has no use for
    /// the other rows (see [`crate::baseline`]).
    EVALS,
    /// Call `visitor` with the evaluator row called `name`, if there is one.
    pick_eval(PickEval::eval),
    EVAL_TYPES,
    EvalRow,
    [StdEvalRow]
);

rows!(
    /// Every core row, `std` first.
    CORES,
    /// Call `visitor` with the core row called `name`, if there is one.
    pick_core(PickCore::core),
    CORE_TYPES,
    CoreRow,
    [StdCoreRow]
);

/// The rows of `component` that can be part of a stack.
///
/// # Panics
///
/// For [`Component::LineEditor`], which is not part of a stack.
pub fn rows(component: Component) -> &'static [&'static Implementation] {
    match component {
        Component::Reader => READERS,
        Component::Printer => PRINTERS,
        Component::Env => ENVS,
        Component::Evaluator => EVALS,
        Component::Core => CORES,
        other => panic!("{other} rows are not part of a stack"),
    }
}

/// The type of the row called `name`, as written in the list above: for tools
/// that generate code which names the row. `Value` in it is
/// [`mal_types::Value`]. `None` if there is no such row.
pub fn row_type(component: Component, name: &str) -> Option<&'static str> {
    let types = match component {
        Component::Reader => READER_TYPES,
        Component::Printer => PRINTER_TYPES,
        Component::Env => ENV_TYPES,
        Component::Evaluator => EVAL_TYPES,
        Component::Core => CORE_TYPES,
        _ => return None,
    };
    let index = rows(component).iter().position(|imp| imp.name == name)?;
    Some(types[index])
}

// ---------------------------------------------------------------------------
// Visiting a whole stack.
// ---------------------------------------------------------------------------

/// Something to do with a whole stack chosen at run time; see [`visit`].
///
/// Rust has no generic closures, so this is the closure: a type whose
/// generic method receives the five row types.
pub trait StackVisitor {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen rows.
    fn visit<R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow, C: CoreRow>(self)
    -> Self::Output;
}

/// Why a selection cannot be turned into a stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackError {
    /// A slot names an implementation that does not exist.
    Unknown {
        /// The component or part.
        slot: Slot,
        /// The name given.
        name: String,
    },
    /// A part is chosen for a component whose row has no such part.
    NoSuchPart {
        /// The part.
        part: Part,
        /// The implementation chosen for it.
        name: String,
        /// The row chosen for its component.
        row: String,
        /// The row that takes the part.
        needs: &'static str,
    },
    /// The stack exists, but this build has no monomorphised copy of it: more
    /// than one row differs from `std`, or a part does. Only [`visit`] fails
    /// this way; [`crate::dynamic`] runs any stack.
    NotCompiled(String),
}

impl fmt::Display for StackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StackError::Unknown { slot, name } => write!(
                f,
                "unknown {slot} implementation `{name}`; `mal --list` shows what is available"
            ),
            StackError::NoSuchPart {
                part,
                name,
                row,
                needs,
            } => {
                let component = part.component().slug();
                write!(
                    f,
                    "--{part} {name} needs --{component} {needs}, but the {component} is `{row}`"
                )
            }
            StackError::NotCompiled(stack) => write!(
                f,
                "this build has no monomorphised copy of {stack}. `--features matrix` compiles \
                 every combination of rows and `--features matrix-parts` every combination of \
                 the parts inside one component; any other stack only ever runs through trait \
                 objects"
            ),
        }
    }
}

impl std::error::Error for StackError {}

/// The row a component has to use for a choice of `part` to have any effect,
/// or `None` if every row takes it.
///
/// Most rows are written in one piece around their crate, so the parts of
/// the reader, printer and environment belong to the `parts` rows. The
/// evaluator's belong to `std`. Diagnostics work on the error of any reader,
/// and every core row is handed a [`Host`].
pub const fn row_taking(part: Part) -> Option<&'static str> {
    match part {
        Part::Lexer
        | Part::IntFormat
        | Part::Escape
        | Part::Symbols
        | Part::ScopeMap
        | Part::Hasher => Some("parts"),
        Part::StackGuard | Part::Observer => Some("std"),
        _ => None,
    }
}

/// Whether `name` can fill `part` while its component uses `row`.
pub(crate) fn fits(part: Part, name: &str, row: &str) -> bool {
    name == "std" || row_taking(part).is_none_or(|needs| needs == row)
}

/// Every slot of a stack: the components, then the parts.
pub fn slots() -> impl Iterator<Item = Slot> {
    COMPONENTS
        .into_iter()
        .map(Slot::Component)
        .chain(Part::ALL.into_iter().map(Slot::Part))
}

/// What can fill `slot` in a stack that reaches `min_step`, `std` first.
pub fn names(slot: Slot, min_step: Step) -> Vec<&'static str> {
    match slot {
        Slot::Component(component) => rows(component)
            .iter()
            .filter(|imp| imp.supports(min_step))
            .map(|imp| imp.name)
            .collect(),
        Slot::Part(part) => parts::implementations(part)
            .iter()
            .map(|imp| imp.name)
            .collect(),
    }
}

/// Check that every slot of `selection` names something that exists, and that
/// every part chosen belongs to the row chosen for its component.
pub fn check(selection: &Selection) -> Result<(), StackError> {
    for slot in slots() {
        let name = selection.get(slot);
        if !names(slot, Step::Repl).contains(&name) {
            return Err(StackError::Unknown {
                slot,
                name: name.to_owned(),
            });
        }
    }
    for part in Part::ALL {
        let (name, row) = (selection.get(part), selection.get(part.component()));
        match row_taking(part) {
            Some(needs) if !fits(part, name, row) => {
                return Err(StackError::NoSuchPart {
                    part,
                    name: name.to_owned(),
                    row: row.to_owned(),
                    needs,
                });
            }
            _ => {}
        }
    }
    Ok(())
}

/// Whether this build has a monomorphised copy of every combination of rows
/// (the `matrix` feature), rather than only of stacks with at most one
/// non-`std` row.
pub const MATRIX: bool = cfg!(feature = "matrix");

/// Whether this build has a monomorphised copy of every combination of the
/// parts inside one component (the `matrix-parts` feature).
pub const MATRIX_PARTS: bool = cfg!(feature = "matrix-parts");

/// The slots of `selection` that are not `std`.
pub fn changed(selection: &Selection) -> Vec<Slot> {
    slots().filter(|s| selection.get(*s) != "std").collect()
}

/// Whether [`visit`] can be called with `selection`, i.e. this build has a
/// monomorphised copy of it.
pub fn is_compiled(selection: &Selection) -> bool {
    if uses_parts(selection) {
        MATRIX_PARTS && is_part_product(selection)
    } else {
        MATRIX || changed(selection).len() <= 1
    }
}

/// The parts `matrix-parts` combines. The others are not on the path of a
/// program that neither fails nor looks outside, so there is nothing to see in
/// a combination.
const COMBINED_PARTS: [Part; 7] = [
    Part::Lexer,
    Part::IntFormat,
    Part::Escape,
    Part::Symbols,
    Part::ScopeMap,
    Part::Hasher,
    Part::StackGuard,
];

/// Whether `selection` differs from `std` only in the parts of one component,
/// which makes it a stack of the `matrix-parts` feature.
fn is_part_product(selection: &Selection) -> bool {
    let mut components = Vec::new();
    for slot in changed(selection) {
        let component = match slot {
            Slot::Component(component) => component,
            Slot::Part(part) if COMBINED_PARTS.contains(&part) => part.component(),
            Slot::Part(_) => return false,
        };
        if !components.contains(&component) {
            components.push(component);
        }
    }
    components.len() == 1
}

fn uses_parts(selection: &Selection) -> bool {
    Part::ALL.iter().any(|part| selection.get(*part) != "std")
}

/// Call `visitor` with the rows `selection` names. The line editor and the
/// read-print flag are not part of a stack and are ignored.
pub fn visit<V: StackVisitor>(selection: &Selection, visitor: V) -> Result<V::Output, StackError> {
    check(selection)?;
    if !is_compiled(selection) {
        return Err(StackError::NotCompiled(label(selection)));
    }
    #[cfg(feature = "matrix-parts")]
    if uses_parts(selection) {
        return Ok(products::dispatch(selection, visitor));
    }
    Ok(dispatch(selection, visitor))
}

const CHECKED: &str = "row names are checked before dispatch";

/// Every combination: one nested dispatch per component.
#[cfg(feature = "matrix")]
fn dispatch<V: StackVisitor>(selection: &Selection, visitor: V) -> V::Output {
    matrix::dispatch(selection, visitor)
}

/// At most one non-`std` row: dispatch on that component only, so only the
/// stacks one swap away from `std` are compiled.
#[cfg(not(feature = "matrix"))]
fn dispatch<V: StackVisitor>(selection: &Selection, visitor: V) -> V::Output {
    let Some(component) = COMPONENTS.into_iter().find(|c| selection.get(*c) != "std") else {
        return visitor.visit::<StdReader, StdPrinter, StdEnv, StdEvalRow, StdCoreRow>();
    };
    let name = selection.get(component);
    let picked = match component {
        Component::Reader => pick_reader(name, swap::Reader(visitor)),
        Component::Printer => pick_printer(name, swap::Printer(visitor)),
        Component::Env => pick_env(name, swap::Env(visitor)),
        Component::Evaluator => pick_eval(name, swap::Eval(visitor)),
        Component::Core => pick_core(name, swap::Core(visitor)),
        other => unreachable!("{other} is not part of a stack"),
    };
    picked.expect(CHECKED)
}

/// Adapters that swap one row into the `std` stack.
#[cfg(not(feature = "matrix"))]
mod swap {
    use super::{
        CoreRow, EnvRow, EvalRow, PickCore, PickEnv, PickEval, PickPrinter, PickReader, PrinterRow,
        ReaderRow, StackVisitor, StdCoreRow, StdEnv, StdEvalRow, StdPrinter, StdReader,
    };

    pub struct Reader<V>(pub V);
    pub struct Printer<V>(pub V);
    pub struct Env<V>(pub V);
    pub struct Eval<V>(pub V);
    pub struct Core<V>(pub V);

    impl<V: StackVisitor> PickReader for Reader<V> {
        type Output = V::Output;
        fn reader<R: ReaderRow>(self) -> V::Output {
            self.0
                .visit::<R, StdPrinter, StdEnv, StdEvalRow, StdCoreRow>()
        }
    }
    impl<V: StackVisitor> PickPrinter for Printer<V> {
        type Output = V::Output;
        fn printer<P: PrinterRow>(self) -> V::Output {
            self.0
                .visit::<StdReader, P, StdEnv, StdEvalRow, StdCoreRow>()
        }
    }
    impl<V: StackVisitor> PickEnv for Env<V> {
        type Output = V::Output;
        fn env<E: EnvRow>(self) -> V::Output {
            self.0
                .visit::<StdReader, StdPrinter, E, StdEvalRow, StdCoreRow>()
        }
    }
    impl<V: StackVisitor> PickEval for Eval<V> {
        type Output = V::Output;
        fn eval<Ev: EvalRow>(self) -> V::Output {
            self.0
                .visit::<StdReader, StdPrinter, StdEnv, Ev, StdCoreRow>()
        }
    }
    impl<V: StackVisitor> PickCore for Core<V> {
        type Output = V::Output;
        fn core<C: CoreRow>(self) -> V::Output {
            self.0
                .visit::<StdReader, StdPrinter, StdEnv, StdEvalRow, C>()
        }
    }
}

/// Adapters that pick every component in turn, carrying the types chosen so
/// far, so every combination of rows is compiled.
#[cfg(feature = "matrix")]
mod matrix {
    use std::marker::PhantomData;

    use mal_traits::Component;

    use super::{
        CHECKED, CoreRow, EnvRow, EvalRow, PickCore, PickEnv, PickEval, PickPrinter, PickReader,
        PrinterRow, ReaderRow, StackVisitor, pick_core, pick_env, pick_eval, pick_printer,
        pick_reader,
    };
    use crate::select::Selection;

    pub fn dispatch<V: StackVisitor>(selection: &Selection, visitor: V) -> V::Output {
        let start = Chosen::<V, ()> {
            selection,
            visitor,
            rows: PhantomData,
        };
        pick_reader(selection.get(Component::Reader), start).expect(CHECKED)
    }

    /// The visitor, the selection, and the row types `T` chosen so far, as
    /// a tuple that grows by one component per step.
    struct Chosen<'a, V, T> {
        selection: &'a Selection,
        visitor: V,
        rows: PhantomData<fn() -> T>,
    }

    impl<'a, V, T> Chosen<'a, V, T> {
        fn then<U>(self) -> Chosen<'a, V, U> {
            Chosen {
                selection: self.selection,
                visitor: self.visitor,
                rows: PhantomData,
            }
        }
    }

    impl<V: StackVisitor> PickReader for Chosen<'_, V, ()> {
        type Output = V::Output;
        fn reader<R: ReaderRow>(self) -> V::Output {
            let name = self.selection.get(Component::Printer);
            pick_printer(name, self.then::<(R,)>()).expect(CHECKED)
        }
    }
    impl<V: StackVisitor, R: ReaderRow> PickPrinter for Chosen<'_, V, (R,)> {
        type Output = V::Output;
        fn printer<P: PrinterRow>(self) -> V::Output {
            let name = self.selection.get(Component::Env);
            pick_env(name, self.then::<(R, P)>()).expect(CHECKED)
        }
    }
    impl<V: StackVisitor, R: ReaderRow, P: PrinterRow> PickEnv for Chosen<'_, V, (R, P)> {
        type Output = V::Output;
        fn env<E: EnvRow>(self) -> V::Output {
            let name = self.selection.get(Component::Evaluator);
            pick_eval(name, self.then::<(R, P, E)>()).expect(CHECKED)
        }
    }
    impl<V: StackVisitor, R: ReaderRow, P: PrinterRow, E: EnvRow> PickEval
        for Chosen<'_, V, (R, P, E)>
    {
        type Output = V::Output;
        fn eval<Ev: EvalRow>(self) -> V::Output {
            let name = self.selection.get(Component::Core);
            pick_core(name, self.then::<(R, P, E, Ev)>()).expect(CHECKED)
        }
    }
    impl<V: StackVisitor, R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow> PickCore
        for Chosen<'_, V, (R, P, E, Ev)>
    {
        type Output = V::Output;
        fn core<C: CoreRow>(self) -> V::Output {
            self.visitor.visit::<R, P, E, Ev, C>()
        }
    }
}

/// Every combination of the parts inside one component, with `std` rows
/// around it.
#[cfg(feature = "matrix-parts")]
mod products {
    use std::marker::PhantomData;

    use mal_parts::{NoObserver, PartsEnv, PartsPrinter, PartsReader, SharedBuilder};
    use mal_traits::parts::{
        Escape, HasherPart, IntFormat, Lexer, ScopeMapPart, StackGuard, Symbols,
    };
    use mal_traits::{Component, Env, Implementation, Part};
    use mal_types::Value;

    use super::{
        CHECKED, EvalRow, StackVisitor, StdCoreRow, StdEnv, StdEvalRow, StdPrinter, StdReader,
        changed,
    };
    use crate::parts::{
        PickEscape, PickGuard, PickHasher, PickIntFormat, PickLexer, PickScopeMap, PickSymbols,
        pick_escape, pick_guard, pick_hasher, pick_int_format, pick_lexer, pick_scope_map,
        pick_symbols,
    };
    use crate::select::{Selection, Slot};

    pub fn dispatch<V: StackVisitor>(selection: &Selection, visitor: V) -> V::Output {
        let component = changed(selection)
            .into_iter()
            .map(|slot| match slot {
                Slot::Component(component) => component,
                Slot::Part(part) => part.component(),
            })
            .next()
            .expect("a stack with parts differs from `std`");
        let chosen = Chosen::<V, ()> {
            selection,
            visitor,
            parts: PhantomData,
        };
        let get = |part: Part| selection.get(part);
        match component {
            Component::Reader => pick_lexer(get(Part::Lexer), chosen),
            Component::Printer => pick_int_format(get(Part::IntFormat), chosen),
            Component::Env => pick_symbols(get(Part::Symbols), chosen),
            Component::Evaluator => pick_guard(get(Part::StackGuard), chosen),
            other => unreachable!("{other} has no part that is combined"),
        }
        .expect(CHECKED)
    }

    /// The visitor, the selection, and the part types chosen so far.
    struct Chosen<'a, V, T> {
        selection: &'a Selection,
        visitor: V,
        parts: PhantomData<fn() -> T>,
    }

    impl<'a, V, T> Chosen<'a, V, T> {
        fn then<U>(self) -> Chosen<'a, V, U> {
            Chosen {
                selection: self.selection,
                visitor: self.visitor,
                parts: PhantomData,
            }
        }
    }

    impl<V: StackVisitor> PickLexer for Chosen<'_, V, ()> {
        type Output = V::Output;
        fn lexer<L: Lexer + Default + 'static>(self) -> V::Output {
            self.visitor
                .visit::<PartsReader<L, SharedBuilder>, StdPrinter, StdEnv, StdEvalRow, StdCoreRow>(
                )
        }
    }

    impl<V: StackVisitor> PickIntFormat for Chosen<'_, V, ()> {
        type Output = V::Output;
        fn int_format<I: IntFormat + Default + Clone + 'static>(self) -> V::Output {
            let name = self.selection.get(Part::Escape);
            pick_escape(name, self.then::<(I,)>()).expect(CHECKED)
        }
    }
    impl<V: StackVisitor, I: IntFormat + Default + Clone + 'static> PickEscape for Chosen<'_, V, (I,)> {
        type Output = V::Output;
        fn escape<X: Escape + Default + Clone + 'static>(self) -> V::Output {
            self.visitor
                .visit::<StdReader, PartsPrinter<I, X>, StdEnv, StdEvalRow, StdCoreRow>()
        }
    }

    impl<V: StackVisitor> PickSymbols for Chosen<'_, V, ()> {
        type Output = V::Output;
        fn symbols<S: Symbols + 'static>(self) -> V::Output {
            let name = self.selection.get(Part::ScopeMap);
            pick_scope_map(name, self.then::<(S,)>()).expect(CHECKED)
        }
    }
    impl<V: StackVisitor, S: Symbols + 'static> PickScopeMap for Chosen<'_, V, (S,)> {
        type Output = V::Output;
        fn scope_map<M: ScopeMapPart>(self) -> V::Output {
            let name = self.selection.get(Part::Hasher);
            pick_hasher(name, self.then::<(S, M)>()).expect(CHECKED)
        }
    }
    impl<V: StackVisitor, S: Symbols + 'static, M: ScopeMapPart> PickHasher for Chosen<'_, V, (S, M)> {
        type Output = V::Output;
        fn hasher<H: HasherPart>(self) -> V::Output {
            self.visitor
                .visit::<StdReader, StdPrinter, PartsEnv<Value, S, M, H>, StdEvalRow, StdCoreRow>()
        }
    }

    impl<V: StackVisitor> PickGuard for Chosen<'_, V, ()> {
        type Output = V::Output;
        fn guard<G: StackGuard + Default + 'static>(self) -> V::Output {
            self.visitor
                .visit::<StdReader, StdPrinter, StdEnv, Guarded<G>, StdCoreRow>()
        }
    }

    /// The `std` evaluator row with another stack guard.
    struct Guarded<G>(PhantomData<G>);

    impl<G: StackGuard + Default + 'static> EvalRow for Guarded<G> {
        const IMPLEMENTATION: &'static Implementation = StdEvalRow::IMPLEMENTATION;
        type For<E: Env<Value = Value> + 'static> = eval_std::StdEvaluator<E, G, NoObserver>;
    }
}

// ---------------------------------------------------------------------------
// Naming stacks and sets of stacks.
// ---------------------------------------------------------------------------

/// The stable label of a stack: its non-`std` rows and parts as `slot=name`
/// pairs joined by `,` in the order of [`slots`], or `std` when everything
/// is `std`. Used as the benchmark group `stack/<label>`.
pub fn label(selection: &Selection) -> String {
    let parts: Vec<String> = changed(selection)
        .into_iter()
        .map(|slot| format!("{slot}={}", selection.get(slot)))
        .collect();
    if parts.is_empty() {
        "std".to_owned()
    } else {
        parts.join(",")
    }
}

/// The selection a [`label`] describes.
pub fn from_label(label: &str) -> Result<Selection, String> {
    let mut selection = Selection::default();
    if label == "std" {
        return Ok(selection);
    }
    for part in label.split(',') {
        let (slug, name) = part
            .split_once('=')
            .ok_or_else(|| format!("`{part}` in stack label `{label}` is not slot=name"))?;
        selection.set(slot(slug)?, name);
    }
    Ok(selection)
}

/// The labels of the types a visitor was called with, for code that has the
/// types but not the selection.
pub fn label_of<R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow, C: CoreRow>() -> String {
    label(&selection_of::<R, P, E, Ev, C>())
}

/// The selection naming the given row types.
pub fn selection_of<R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow, C: CoreRow>() -> Selection
{
    let mut selection = Selection::default();
    selection.set(Component::Reader, R::IMPLEMENTATION.name);
    selection.set(Component::Printer, P::IMPLEMENTATION.name);
    selection.set(Component::Env, E::IMPLEMENTATION.name);
    selection.set(Component::Evaluator, Ev::IMPLEMENTATION.name);
    selection.set(Component::Core, C::IMPLEMENTATION.name);
    selection
}

/// The highest step every row of `selection` reaches: what the stack as a
/// whole can be expected to pass. `None` if a row is unknown.
pub fn highest_step(selection: &Selection) -> Option<Step> {
    COMPONENTS
        .into_iter()
        .map(|c| {
            rows(c)
                .iter()
                .find(|imp| imp.name == selection.get(c))
                .map(|imp| imp.highest_step)
        })
        .try_fold(Step::Mal, |lowest, step| Some(lowest.min(step?)))
}

/// The slot called `slug`, if a stack has one.
fn slot(slug: &str) -> Result<Slot, String> {
    slots().find(|slot| slot.slug() == slug).ok_or_else(|| {
        format!(
            "`{slug}` is not part of a stack; use one of {}",
            slots().map(Slot::slug).collect::<Vec<_>>().join(", ")
        )
    })
}

/// A set of stacks: for each slot, the implementations to combine. The stacks
/// are every combination of one per slot.
///
/// Written as a spec, slots are separated by whitespace or `;` and names by
/// `,`; `*` means everything that can fill the slot (and reaches
/// `stepA_mal`), and a slot left out is `std`:
///
/// ```text
/// reader=nom,winnow env=*        2 readers x 14 environments
/// printer=* ; env=rustc-hash     every printer on the rustc-hash env
/// lexer=* hasher=ahash,fnv       every lexer x 2 hashers, on the `parts` rows
/// all                            every combination of rows
/// sweep                          std, and every row swapped in alone
/// parts                          std, and every part swapped in alone
/// pairwise                       every *pair* of rows and parts, see below
/// sweep + reader=* env=*         several sets together
/// ```
///
/// Naming a part switches a `std` component to the row that takes it (see
/// [`Selection::set`]); combinations of a part with a row that does not take
/// it are left out.
///
/// With parts there are far too many combinations to run, so `pairwise` is
/// the set to test with: a few hundred stacks chosen so that any two
/// implementations of different slots meet in at least one of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackSet {
    stacks: Vec<Selection>,
}

impl StackSet {
    /// The one-at-a-time sweep: the `std` stack, then every row that reaches
    /// `stepA_mal` swapped into it alone. This is what a default build has
    /// compiled, and the baseline [`with_singles`](Self::with_singles) adds.
    pub fn sweep() -> Self {
        Self::one_at_a_time(COMPONENTS.map(Slot::Component))
    }

    /// The same sweep one level down: every part swapped in alone, on the row
    /// that takes it.
    pub fn parts() -> Self {
        Self::one_at_a_time(Part::ALL.map(Slot::Part))
    }

    fn one_at_a_time(slots: impl IntoIterator<Item = Slot>) -> Self {
        let mut set = Self { stacks: Vec::new() };
        for slot in slots {
            set.extend(names(slot, Step::Mal).into_iter().map(|name| {
                let mut selection = Selection::default();
                selection.set(slot, name);
                selection
            }));
        }
        set
    }

    /// Stacks in which every two implementations that can be combined are
    /// combined at least once; see [`crate::pairwise`].
    pub fn pairwise() -> Self {
        let mut set = Self { stacks: Vec::new() };
        set.extend(pairwise::stacks());
        set
    }

    /// Parse a spec (see the type docs).
    pub fn parse(spec: &str) -> Result<Self, String> {
        let spec = spec.trim();
        if spec.contains('+') {
            let mut union = Self { stacks: Vec::new() };
            for part in spec.split('+') {
                union.extend(Self::parse(part)?.stacks);
            }
            return Ok(union);
        }
        match spec {
            "sweep" => return Ok(Self::sweep()),
            "parts" => return Ok(Self::parts()),
            "pairwise" => return Ok(Self::pairwise()),
            "all" => return Self::parse("reader=* printer=* env=* eval=* core=*"),
            _ => {}
        }
        let mut choices: Vec<(Slot, Vec<&'static str>)> =
            slots().map(|slot| (slot, vec!["std"])).collect();
        for part in spec.split([' ', '\t', '\n', ';']).filter(|p| !p.is_empty()) {
            let (slug, wanted) = part
                .split_once('=')
                .ok_or_else(|| format!("`{part}` is not slot=name[,name...]"))?;
            let slot = slot(slug)?;
            let available = names(slot, Step::Repl);
            let mut chosen = Vec::new();
            for name in wanted.split(',').filter(|n| !n.is_empty()) {
                if name == "*" {
                    chosen.extend(names(slot, Step::Mal));
                    continue;
                }
                let known = available.iter().find(|n| **n == name).ok_or_else(|| {
                    format!(
                        "unknown {slot} implementation `{name}`; available: {}",
                        available.join(", ")
                    )
                })?;
                chosen.push(known);
            }
            if chosen.is_empty() {
                return Err(format!("`{part}` names nothing"));
            }
            for (_, names) in choices.iter_mut().filter(|(s, _)| *s == slot) {
                names.clone_from(&chosen);
            }
        }
        // Components come before parts, so a part that needs a row other than
        // `std` can still switch to it.
        let mut stacks = vec![Selection::default()];
        for (slot, names) in choices {
            stacks = stacks
                .iter()
                .flat_map(|base| {
                    names.iter().map(move |name| {
                        let mut s = base.clone();
                        s.set(slot, name);
                        s
                    })
                })
                .filter(|s| check(s).is_ok())
                .collect();
        }
        if stacks.is_empty() {
            return Err(format!(
                "nothing in `{spec}` can be combined: the parts named do not belong to the rows named"
            ));
        }
        let mut set = Self { stacks: Vec::new() };
        set.extend(stacks);
        Ok(set)
    }

    /// Add the `std` stack and, for every row or part any stack uses, the
    /// stack with only that swapped in. Those are what an interaction is
    /// measured against: how much faster or slower a combination is than its
    /// rows are on their own.
    #[must_use]
    pub fn with_singles(mut self) -> Self {
        let mut singles = vec![Selection::default()];
        for stack in &self.stacks {
            for slot in changed(stack) {
                let mut single = Selection::default();
                single.set(slot, stack.get(slot));
                singles.push(single);
            }
        }
        let rest = std::mem::take(&mut self.stacks);
        self.extend(singles);
        self.extend(rest);
        self
    }

    /// Whether every stack has a monomorphised copy in this build, which is
    /// what a benchmark needs (see [`is_compiled`]). Running or testing a
    /// stack does not.
    pub fn is_compiled(&self) -> bool {
        self.stacks.iter().all(is_compiled)
    }

    /// The cargo features a build needs to have a monomorphised copy of every
    /// stack.
    ///
    /// # Errors
    ///
    /// The label of a stack no feature compiles.
    pub fn features(&self) -> Result<Vec<&'static str>, String> {
        let mut features = Vec::new();
        for stack in &self.stacks {
            let feature = match (uses_parts(stack), changed(stack).len()) {
                (false, 0 | 1) => continue,
                (false, _) => "matrix",
                (true, _) if is_part_product(stack) => "matrix-parts",
                (true, _) => return Err(label(stack)),
            };
            if !features.contains(&feature) {
                features.push(feature);
            }
        }
        Ok(features)
    }

    /// The stacks, in a stable order with duplicates removed.
    pub fn stacks(&self) -> &[Selection] {
        &self.stacks
    }

    fn extend(&mut self, stacks: impl IntoIterator<Item = Selection>) {
        for stack in stacks {
            if !self.stacks.contains(&stack) {
                self.stacks.push(stack);
            }
        }
    }
}

/// The set named by the `MAL_STACKS` environment variable, or the sweep
/// when it is unset. Benchmarks and consistency tests use this so one
/// variable chooses the combinations everywhere.
pub fn from_env() -> Result<StackSet, String> {
    match std::env::var("MAL_STACKS") {
        Ok(spec) if !spec.trim().is_empty() => {
            StackSet::parse(&spec).map_err(|e| format!("MAL_STACKS: {e}"))
        }
        _ => Ok(StackSet::sweep()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Label;
    impl StackVisitor for Label {
        type Output = String;
        fn visit<R: ReaderRow, P: PrinterRow, E: EnvRow, Ev: EvalRow, C: CoreRow>(self) -> String {
            label_of::<R, P, E, Ev, C>()
        }
    }

    #[test]
    fn labels_round_trip() {
        for stack in StackSet::sweep().stacks() {
            let label = label(stack);
            assert_eq!(&from_label(&label).unwrap(), stack, "{label}");
            assert_eq!(visit(stack, Label).unwrap(), label);
        }
        assert_eq!(label(&Selection::default()), "std");
    }

    #[test]
    fn row_names_are_label_safe() {
        for component in COMPONENTS {
            for imp in rows(component) {
                assert!(
                    imp.name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                    "{component}/{} cannot be part of a stack label",
                    imp.name
                );
                assert_eq!(
                    imp.component, component,
                    "{} is listed under {component}",
                    imp.name
                );
            }
        }
    }

    #[test]
    fn row_types_are_the_ones_listed() {
        let ty = |component, name| row_type(component, name).map(|ty| ty.replace(' ', ""));
        assert_eq!(
            ty(Component::Reader, "nom").as_deref(),
            Some("reader_nom::NomReader")
        );
        assert_eq!(
            ty(Component::Env, "fnv").as_deref(),
            Some("env_fnv::FnvEnv<Value>")
        );
        assert_eq!(ty(Component::Env, "nope"), None);
        assert_eq!(ty(Component::LineEditor, "std"), None);
    }

    #[test]
    fn specs_expand_to_products() {
        let set = StackSet::parse("reader=nom,winnow; env=std,rustc-hash").unwrap();
        let labels: Vec<String> = set.stacks().iter().map(label).collect();
        assert_eq!(
            labels,
            [
                "reader=nom",
                "reader=nom,env=rustc-hash",
                "reader=winnow",
                "reader=winnow,env=rustc-hash"
            ]
        );
        assert_eq!(set.is_compiled(), MATRIX);
        let with_singles: Vec<String> = set.with_singles().stacks().iter().map(label).collect();
        assert_eq!(
            with_singles,
            [
                "std",
                "reader=nom",
                "env=rustc-hash",
                "reader=winnow",
                "reader=nom,env=rustc-hash",
                "reader=winnow,env=rustc-hash"
            ]
        );
        assert!(
            StackSet::parse("reader=nope")
                .unwrap_err()
                .contains("unknown reader implementation")
        );
        assert!(StackSet::parse("line-editor=std").is_err());
        assert!(StackSet::sweep().is_compiled());
    }

    #[test]
    fn specs_can_name_parts() {
        let labels = |spec: &str| -> Vec<String> {
            let set = StackSet::parse(spec).unwrap();
            for stack in set.stacks() {
                assert_eq!(check(stack), Ok(()));
                assert_eq!(&from_label(&label(stack)).unwrap(), stack);
            }
            set.stacks().iter().map(label).collect()
        };
        assert_eq!(
            labels("hasher=std,fnv reader=nom"),
            ["reader=nom", "reader=nom,env=parts,hasher=fnv"]
        );
        // `env-fnv` is one piece, so only the `parts` environment takes ahash.
        assert_eq!(
            labels("env=fnv,parts hasher=std,ahash"),
            ["env=fnv", "env=parts", "env=parts,hasher=ahash"]
        );
        assert_eq!(
            labels("reader=nom diagnostics=caret"),
            ["reader=nom,diagnostics=caret"]
        );
        assert_eq!(
            labels("reader=nom + env=fnv + reader=nom,std"),
            ["reader=nom", "env=fnv", "std"]
        );
        let err = StackSet::parse("env=fnv hasher=ahash").unwrap_err();
        assert!(err.contains("do not belong"), "{err}");
        assert!(!StackSet::parts().is_compiled());
    }

    #[test]
    fn a_part_needs_a_row_that_takes_it() {
        let mut selection = Selection::default();
        selection.set(Part::Hasher, "fnv");
        assert_eq!(selection.get(Component::Env), "parts");
        assert_eq!(check(&selection), Ok(()));
        selection.set(Component::Env, "lasso");
        assert_eq!(
            check(&selection).unwrap_err().to_string(),
            "--hasher fnv needs --env parts, but the env is `lasso`"
        );
    }

    #[test]
    fn star_skips_rows_below_step_a() {
        let set = StackSet::parse("reader=*").unwrap();
        assert!(
            set.stacks()
                .iter()
                .all(|s| s.get(Component::Reader) != "lexpr")
        );
        assert_eq!(
            highest_step(&Selection::for_implementation(
                &reader_lexpr::IMPLEMENTATION
            )),
            Some(Step::Repl)
        );
    }

    #[test]
    fn visiting_combinations_needs_the_matrix_feature() {
        let mut selection = Selection::default();
        selection.set(Component::Reader, "nom");
        selection.set(Component::Env, "fnv");
        let result = visit(&selection, Label);
        if MATRIX {
            assert_eq!(result.unwrap(), "reader=nom,env=fnv");
        } else {
            let err = result.unwrap_err().to_string();
            assert!(err.contains("reader=nom,env=fnv"), "{err}");
            assert!(err.contains("--features matrix"), "{err}");
        }
    }
}

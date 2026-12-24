//! The workloads at growing sizes, for every row and part whose input has a
//! size; see `mal_bench::scale`.

use mal::parts::{self, PickEscape, PickHasher, PickLexer, PickScopeMap, PickSymbols};
use mal::stack::{
    self, EnvRow, PickEnv, PickPrinter, PickReader, PrinterRow, ReaderRow, StdReader,
};
use mal_bench::{GroupId, Harness, scale};
use mal_parts::{OwnedSymbols, PartsEnv, PartsReader, SharedBuilder, SipHasher, StdScope};
use mal_traits::parts::{Escape, HasherPart, Lexer, ScopeMapPart, Symbols};
use mal_traits::{Env, Part, ReadOutcome, Reader, Step};
use mal_types::Value;

/// Measure everything that has a size to vary.
pub fn all(h: &mut impl Harness) {
    for imp in stack::READERS.iter().copied() {
        if imp.supports(Step::ReadPrint) {
            stack::pick_reader(imp.name, Scale::new(h, imp));
        }
    }
    for imp in stack::PRINTERS.iter().copied() {
        stack::pick_printer(imp.name, Scale::new(h, imp));
    }
    for imp in stack::ENVS.iter().copied() {
        stack::pick_env(imp.name, Scale::new(h, imp));
    }
    for part in Part::ALL {
        for imp in parts::implementations(part) {
            let scale = Scale::new(h, imp);
            match part {
                Part::Lexer => parts::pick_lexer(imp.name, scale),
                Part::Escape => parts::pick_escape(imp.name, scale),
                Part::Symbols => parts::pick_symbols(imp.name, scale),
                Part::ScopeMap => parts::pick_scope_map(imp.name, scale),
                Part::Hasher => parts::pick_hasher(imp.name, scale),
                // The input has no size, or it is measured below.
                _ => None,
            };
        }
    }
    for choice in parts::SEGMENTERS {
        let segmenter = (choice.make)();
        scale::text_call(h, choice.part, "segments", || {
            |text: &str| segmenter.segments(text).len()
        });
    }
}

struct Scale<'a, H> {
    h: &'a mut H,
    id: GroupId,
}

impl<'a, H: Harness> Scale<'a, H> {
    fn new(h: &'a mut H, id: impl Into<GroupId>) -> Self {
        Self { h, id: id.into() }
    }

    fn env<E: Env<Value = Value> + Default>(self) {
        #[allow(clippy::cast_possible_wrap)] // Scopes have at most 1024 symbols.
        scale::env(self.h, self.id, E::default, |i| Value::Int(i as i64));
    }
}

impl<H: Harness> PickReader for Scale<'_, H> {
    type Output = ();
    fn reader<R: ReaderRow>(self) {
        scale::reader(self.h, self.id, R::default);
    }
}

impl<H: Harness> PickPrinter for Scale<'_, H> {
    type Output = ();
    fn printer<P: PrinterRow>(self) {
        let list = |size| match StdReader.read_str(&scale::list_source(size)) {
            Ok(ReadOutcome::Form(value)) => (size, value),
            other => panic!("a list of {size} items does not read: {other:?}"),
        };
        let values = scale::LISTS.map(list);
        scale::printer(self.h, self.id, &P::default(), &values);
    }
}

impl<H: Harness> PickEnv for Scale<'_, H> {
    type Output = ();
    fn env<E: EnvRow>(self) {
        self.env::<E>();
    }
}

impl<H: Harness> PickLexer for Scale<'_, H> {
    type Output = ();
    fn lexer<T: Lexer + Default + 'static>(self) {
        scale::reader(self.h, self.id, || {
            PartsReader::new(T::default(), SharedBuilder)
        });
    }
}

impl<H: Harness> PickEscape for Scale<'_, H> {
    type Output = ();
    fn escape<T: Escape + Default + 'static>(self) {
        scale::text_call(self.h, self.id, "escape", || {
            let (escape, mut out) = (T::default(), String::new());
            move |text: &str| {
                out.clear();
                escape.escape_into(text, &mut out);
                out.len()
            }
        });
    }
}

impl<H: Harness> PickSymbols for Scale<'_, H> {
    type Output = ();
    fn symbols<S: Symbols + 'static>(self) {
        self.env::<PartsEnv<Value, S, StdScope, SipHasher>>();
    }
}

impl<H: Harness> PickScopeMap for Scale<'_, H> {
    type Output = ();
    fn scope_map<M: ScopeMapPart>(self) {
        self.env::<PartsEnv<Value, OwnedSymbols, M, SipHasher>>();
    }
}

impl<X: Harness> PickHasher for Scale<'_, X> {
    type Output = ();
    fn hasher<H: HasherPart>(self) {
        self.env::<PartsEnv<Value, OwnedSymbols, StdScope, H>>();
    }
}

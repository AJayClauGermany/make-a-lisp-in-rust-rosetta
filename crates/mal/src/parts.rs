//! The implementations of every part, by name.
//!
//! This is [`crate::stack`]'s row lists one level down. A part is chosen at
//! run time, so each list pairs a table entry with a way to make the thing
//! behind it, hidden behind its trait; [`crate::dynamic`] plugs the results
//! together. Adding a part implementation means adding its type to one list.
//!
//! The parts of the environment and the evaluator are not object safe (see
//! [`mal_traits::parts`]), so for those the combination is made here and
//! hidden as a whole: [`env()`] and [`evaluator`].

use std::marker::PhantomData;
use std::rc::Rc;

use mal_parts::{DebugEval, DepthLimit, NoGuard, NoObserver, PartsEnv};
use mal_traits::erased::{DynEnv, DynEvaluator, DynPrinter};
use mal_traits::parts::{
    Clock, Console, Diagnostics, Escape, Files, HasherPart, IntFormat, Lexer, Observer,
    ScopeMapPart, Segmenter, StackGuard, Symbols,
};
use mal_traits::{Part, PartImplementation, PartRow};
use mal_types::{MalError, Value};

use eval_std::StdEvaluator;

/// One way to fill a part: its table entry, and how to make one.
pub struct Choice<T: ?Sized> {
    /// The table entry.
    pub part: &'static PartImplementation,
    /// Makes a fresh one.
    pub make: fn() -> Rc<T>,
    /// The type, as written in the list.
    ty: &'static str,
}

/// The implementations of an object-safe part. With a visitor, also a
/// function that calls it with the type of a given name, for benchmarks: they
/// must not time the trait object.
macro_rules! choices {
    (
        $(#[$doc:meta])* $list:ident: dyn $part:ident,
        $(#[$pick_doc:meta])* $pick:ident($visitor:ident :: $method:ident),
        [$($ty:ty),+ $(,)?]
    ) => {
        choices!($(#[$doc])* $list: dyn $part, [$($ty),+]);

        $(#[$pick_doc])*
        pub fn $pick<V: $visitor>(name: &str, visitor: V) -> Option<V::Output> {
            $(
                if name == <$ty as PartRow>::PART.name {
                    return Some(visitor.$method::<$ty>());
                }
            )+
            None
        }
    };
    ($(#[$doc:meta])* $list:ident: dyn $part:ident, [$($ty:ty),+ $(,)?]) => {
        $(#[$doc])*
        pub const $list: &[Choice<dyn $part>] = &[$(Choice {
            part: <$ty as PartRow>::PART,
            make: || Rc::new(<$ty>::default()),
            ty: stringify!($ty),
        }),+];
    };
}

/// Something to do with a lexer chosen by name; see [`pick_lexer`].
pub trait PickLexer {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen type.
    fn lexer<T: Lexer + Default + 'static>(self) -> Self::Output;
}

/// Something to do with an integer format chosen by name; see [`pick_int_format`].
pub trait PickIntFormat {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen type.
    fn int_format<T: IntFormat + Default + Clone + 'static>(self) -> Self::Output;
}

/// Something to do with a string escaper chosen by name; see [`pick_escape`].
pub trait PickEscape {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen type.
    fn escape<T: Escape + Default + Clone + 'static>(self) -> Self::Output;
}

choices!(
    /// Every lexer.
    LEXERS: dyn Lexer,
    /// Call `visitor` with the lexer called `name`, if there is one.
    pick_lexer(PickLexer::lexer),
    [
        mal_parts::StdLexer,
        reader_logos::LogosLexer,
        reader_regex::RegexLexer,
    ]
);

choices!(
    /// Every way to show a syntax error.
    DIAGNOSTICS: dyn Diagnostics,
    [
        mal_parts::MessageDiagnostics,
        mal_parts::CaretDiagnostics,
        diagnostics_ariadne::AriadneDiagnostics,
        diagnostics_codespan_reporting::CodespanDiagnostics,
        diagnostics_annotate_snippets::AnnotateDiagnostics,
    ]
);

choices!(
    /// Every integer format.
    INT_FORMATS: dyn IntFormat,
    /// Call `visitor` with the integer format called `name`, if there is one.
    pick_int_format(PickIntFormat::int_format),
    [
        mal_parts::StdIntFormat,
        printer_itoa::ItoaFormat,
        printer_lexical::LexicalFormat,
        printer_ufmt::UfmtFormat,
        int_format_numtoa::NumtoaFormat,
    ]
);

choices!(
    /// Every string escaper.
    ESCAPES: dyn Escape,
    /// Call `visitor` with the string escaper called `name`, if there is one.
    pick_escape(PickEscape::escape),
    [
        mal_parts::CharEscape,
        printer_memchr::MemchrEscape,
        escape_aho_corasick::AhoCorasickEscape,
    ]
);

choices!(
    /// Every clock.
    CLOCKS: dyn Clock,
    [
        mal_parts::StdClock,
        clock_jiff::JiffClock,
        clock_quanta::QuantaClock,
    ]
);

choices!(
    /// Every file system.
    FILES: dyn Files,
    [mal_parts::StdFiles, files_fs_err::FsErrFiles]
);

choices!(
    /// Every string segmenter.
    SEGMENTERS: dyn Segmenter,
    [
        mal_parts::CharSegmenter,
        segmenter_unicode_segmentation::GraphemeSegmenter,
    ]
);

choices!(
    /// Every console. [`mal_parts::MemoryConsole`] is not one: it is given to
    /// an interpreter by code that wants to look at it.
    CONSOLES: dyn Console,
    [mal_parts::StdConsole]
);

/// Make the implementation called `name`, if the list has it.
pub fn make<T: ?Sized>(choices: &[Choice<T>], name: &str) -> Option<Rc<T>> {
    choices
        .iter()
        .find(|choice| choice.part.name == name)
        .map(|choice| (choice.make)())
}

/// Defines, for one generic part, the list of its table entries and a
/// function that calls a visitor with the type of a given name; the same
/// arrangement as `rows!` in [`crate::stack`].
macro_rules! part_types {
    (
        $(#[$list_doc:meta])* $list:ident,
        $(#[$pick_doc:meta])* $pick:ident($visitor:ident :: $method:ident),
        $types:ident,
        [$($ty:ty),+ $(,)?]
    ) => {
        $(#[$list_doc])*
        pub const $list: &[&PartImplementation] = &[$(<$ty as PartRow>::PART),+];

        const $types: &[&str] = &[$(stringify!($ty)),+];

        $(#[$pick_doc])*
        pub fn $pick<V: $visitor>(name: &str, visitor: V) -> Option<V::Output> {
            $(
                if name == <$ty as PartRow>::PART.name {
                    return Some(visitor.$method::<$ty>());
                }
            )+
            None
        }
    };
}

/// Something to do with a symbol table chosen by name; see [`pick_symbols`].
pub trait PickSymbols {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen type.
    fn symbols<S: Symbols + 'static>(self) -> Self::Output;
}

/// Something to do with a scope map chosen by name; see [`pick_scope_map`].
pub trait PickScopeMap {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen type.
    fn scope_map<M: ScopeMapPart>(self) -> Self::Output;
}

/// Something to do with a hasher chosen by name; see [`pick_hasher`].
pub trait PickHasher {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen type.
    fn hasher<H: HasherPart>(self) -> Self::Output;
}

/// Something to do with a stack guard chosen by name; see [`pick_guard`].
pub trait PickGuard {
    /// What the visitor returns.
    type Output;
    /// Called with the chosen type.
    fn guard<G: StackGuard + Default + 'static>(self) -> Self::Output;
}

part_types!(
    /// Every symbol table.
    SYMBOLS,
    /// Call `visitor` with the symbol table called `name`, if there is one.
    pick_symbols(PickSymbols::symbols),
    SYMBOLS_TYPES,
    [
        mal_parts::OwnedSymbols,
        mal_parts::SharedSymbols,
        env_lasso::LassoSymbols,
        symbols_string_interner::InternedSymbols,
    ]
);

part_types!(
    /// Every scope map.
    SCOPE_MAPS,
    /// Call `visitor` with the scope map called `name`, if there is one.
    pick_scope_map(PickScopeMap::scope_map),
    SCOPE_MAP_TYPES,
    [
        mal_parts::StdScope,
        mal_parts::BTreeScope,
        env_hashbrown::HashbrownScope,
        env_indexmap::IndexMapScope,
        env_imbl::ImblScope,
        env_rpds::RpdsScope,
        env_smallvec::SmallVecScope,
        scope_map_litemap::LiteMapScope,
    ]
);

part_types!(
    /// Every hasher. Scope maps that do not hash ignore the choice.
    HASHERS,
    /// Call `visitor` with the hasher called `name`, if there is one.
    pick_hasher(PickHasher::hasher),
    HASHER_TYPES,
    [
        mal_parts::SipHasher,
        env_rustc_hash::FxHasher,
        env_ahash::AHasher,
        env_foldhash::FoldHasher,
        env_fnv::FnvHasher,
        env_rapidhash::RapidHasher,
        hasher_xxhash_rust::Xxh3Hasher,
    ]
);

part_types!(
    /// Every stack guard.
    STACK_GUARDS,
    /// Call `visitor` with the stack guard called `name`, if there is one.
    pick_guard(PickGuard::guard),
    STACK_GUARD_TYPES,
    [NoGuard, DepthLimit, stack_guard_stacker::StackerGuard]
);

/// Every observer.
pub const OBSERVERS: &[&PartImplementation] = &[NoObserver::PART, DebugEval::<(), ()>::PART];

/// The environment over the named symbol table, scope map and hasher, or
/// `None` if one of them does not exist.
pub fn env(symbols: &str, scope_map: &str, hasher: &str) -> Option<DynEnv<Value>> {
    struct ThenMap<'a>(&'a str, &'a str);
    struct ThenHasher<'a, S>(&'a str, PhantomData<S>);
    struct Finish<S, M>(PhantomData<(S, M)>);

    impl PickSymbols for ThenMap<'_> {
        type Output = Option<DynEnv<Value>>;
        fn symbols<S: Symbols + 'static>(self) -> Self::Output {
            pick_scope_map(self.0, ThenHasher::<S>(self.1, PhantomData))?
        }
    }
    impl<S: Symbols + 'static> PickScopeMap for ThenHasher<'_, S> {
        type Output = Option<DynEnv<Value>>;
        fn scope_map<M: ScopeMapPart>(self) -> Self::Output {
            pick_hasher(self.0, Finish::<S, M>(PhantomData))
        }
    }
    impl<S: Symbols + 'static, M: ScopeMapPart> PickHasher for Finish<S, M> {
        type Output = DynEnv<Value>;
        fn hasher<H: HasherPart>(self) -> DynEnv<Value> {
            DynEnv::new(PartsEnv::<Value, S, M, H>::new())
        }
    }

    pick_symbols(symbols, ThenMap(scope_map, hasher))?
}

/// The `std` evaluator, over hidden environments, with the named stack guard
/// and observer, or `None` if one of them does not exist. An observer that
/// prints does so with `printer` to `console`.
pub fn evaluator(
    stack_guard: &str,
    observer: &str,
    printer: DynPrinter<Value>,
    console: Rc<dyn Console>,
) -> Option<DynEvaluator<DynEnv<Value>, MalError>> {
    struct ThenObserver<O>(O);
    impl<O: Observer<DynEnv<Value>> + 'static> PickGuard for ThenObserver<O> {
        type Output = DynEvaluator<DynEnv<Value>, MalError>;
        fn guard<G: StackGuard + Default + 'static>(self) -> Self::Output {
            Rc::new(StdEvaluator::with_parts(G::default(), self.0))
        }
    }

    match observer {
        "std" => pick_guard(stack_guard, ThenObserver(NoObserver)),
        "debug-eval" => pick_guard(stack_guard, ThenObserver(DebugEval::new(printer, console))),
        _ => None,
    }
}

/// The table entries of every implementation of `part`, `std` first.
pub fn implementations(part: Part) -> Vec<&'static PartImplementation> {
    fn entries<T: ?Sized>(choices: &[Choice<T>]) -> Vec<&'static PartImplementation> {
        choices.iter().map(|choice| choice.part).collect()
    }
    match part {
        Part::Lexer => entries(LEXERS),
        Part::Diagnostics => entries(DIAGNOSTICS),
        Part::IntFormat => entries(INT_FORMATS),
        Part::Escape => entries(ESCAPES),
        Part::Symbols => SYMBOLS.to_vec(),
        Part::ScopeMap => SCOPE_MAPS.to_vec(),
        Part::Hasher => HASHERS.to_vec(),
        Part::StackGuard => STACK_GUARDS.to_vec(),
        Part::Observer => OBSERVERS.to_vec(),
        Part::Clock => entries(CLOCKS),
        Part::Files => entries(FILES),
        Part::Segmenter => entries(SEGMENTERS),
        Part::Console => entries(CONSOLES),
        other => unreachable!("part `{other}` has no list of implementations"),
    }
}

/// The type of the implementation of `part` called `name`, as written in the
/// lists above: for tools that generate code which names it. `None` if there
/// is no such implementation.
pub fn part_type(part: Part, name: &str) -> Option<&'static str> {
    fn types<T: ?Sized>(choices: &[Choice<T>]) -> Vec<&'static str> {
        choices.iter().map(|choice| choice.ty).collect()
    }
    let types = match part {
        Part::Lexer => types(LEXERS),
        Part::Diagnostics => types(DIAGNOSTICS),
        Part::IntFormat => types(INT_FORMATS),
        Part::Escape => types(ESCAPES),
        Part::Symbols => SYMBOLS_TYPES.to_vec(),
        Part::ScopeMap => SCOPE_MAP_TYPES.to_vec(),
        Part::Hasher => HASHER_TYPES.to_vec(),
        Part::StackGuard => STACK_GUARD_TYPES.to_vec(),
        Part::Observer => vec!["mal_parts::NoObserver", "mal_parts::DebugEval"],
        Part::Clock => types(CLOCKS),
        Part::Files => types(FILES),
        Part::Segmenter => types(SEGMENTERS),
        Part::Console => types(CONSOLES),
        other => unreachable!("part `{other}` has no list of implementations"),
    };
    let index = implementations(part)
        .iter()
        .position(|imp| imp.name == name)?;
    Some(types[index])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_has_a_std_default_and_unique_label_safe_names() {
        for part in Part::ALL {
            let entries = implementations(part);
            assert_eq!(entries[0].name, "std", "{part}: the default comes first");
            for (i, entry) in entries.iter().enumerate() {
                assert_eq!(
                    entry.part, part,
                    "{part}/{} is in the wrong list",
                    entry.name
                );
                assert!(
                    !entries[..i].iter().any(|e| e.name == entry.name),
                    "{part}/{} is listed twice",
                    entry.name
                );
                assert!(
                    entry
                        .name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                    "{part}/{} cannot be part of a stack label",
                    entry.name
                );
            }
        }
    }

    #[test]
    fn every_part_has_a_type() {
        for part in Part::ALL {
            for imp in implementations(part) {
                assert!(part_type(part, imp.name).is_some(), "{part}/{}", imp.name);
            }
            assert_eq!(part_type(part, "nope"), None);
        }
        assert_eq!(
            part_type(Part::Hasher, "fnv").map(|ty| ty.replace(' ', "")),
            Some("env_fnv::FnvHasher".to_owned())
        );
    }

    /// Every environment the parts can make behaves like every other: the
    /// whole product, which the type-erased interpreter never compiles more
    /// than an environment's worth of code for.
    #[test]
    fn every_combination_of_env_parts_is_an_environment() {
        for symbols in SYMBOLS {
            for map in SCOPE_MAPS {
                for hasher in HASHERS {
                    mal_testkit::check_env(|| {
                        env(symbols.name, map.name, hasher.name).expect("listed parts exist")
                    });
                }
            }
        }
        assert!(env("std", "std", "nope").is_none());
        assert!(env("nope", "std", "std").is_none());
    }

    #[test]
    fn every_combination_of_reader_and_printer_parts_conforms() {
        use mal_parts::{PartsPrinter, PartsReader, SharedBuilder};
        for lexer in LEXERS {
            mal_testkit::check_reader(|| PartsReader::new((lexer.make)(), SharedBuilder));
        }
        for ints in INT_FORMATS {
            for escape in ESCAPES {
                mal_testkit::check_printer(&PartsPrinter::new((ints.make)(), (escape.make)()));
            }
        }
    }
}

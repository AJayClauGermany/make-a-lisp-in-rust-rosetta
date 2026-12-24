//! The vocabulary below [`Component`]: the separable jobs *inside* a
//! component, each of which can be implemented by its own crate.

use std::fmt;

use crate::{Component, CrateRef};

/// One separable job inside a [`Component`].
///
/// The components follow the file layout of the mal guide, which is coarse:
/// two printers that differ only in how they format an integer are two whole
/// printers. A part is the piece that actually differs. Each part has a trait
/// in [`crate::parts`], and a component assembled from parts accepts any
/// implementation of each, so the choices multiply instead of being written
/// out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Part {
    /// Reader: source text to tokens ([`Lexer`](crate::parts::Lexer)).
    Lexer,
    /// Reader: showing a syntax error in its source
    /// ([`Diagnostics`](crate::parts::Diagnostics)). Not in the mal guide.
    Diagnostics,
    /// Printer: integers to digits ([`IntFormat`](crate::parts::IntFormat)).
    IntFormat,
    /// Printer: string escaping ([`Escape`](crate::parts::Escape)).
    Escape,
    /// Environment: how a symbol becomes a map key
    /// ([`Symbols`](crate::parts::Symbols)).
    Symbols,
    /// Environment: the map behind one scope
    /// ([`ScopeMap`](crate::parts::ScopeMap)).
    ScopeMap,
    /// Environment: the hash function of a hashing scope map
    /// ([`HasherPart`](crate::parts::HasherPart)).
    Hasher,
    /// Evaluator: what happens when evaluation recurses
    /// ([`StackGuard`](crate::parts::StackGuard)).
    StackGuard,
    /// Evaluator: watching each evaluation step
    /// ([`Observer`](crate::parts::Observer)).
    Observer,
    /// Core: the time behind `time-ms` ([`Clock`](crate::parts::Clock)).
    Clock,
    /// Core: the files behind `slurp` ([`Files`](crate::parts::Files)).
    Files,
    /// Core: what `count` and `seq` consider one character of a string
    /// ([`Segmenter`](crate::parts::Segmenter)).
    Segmenter,
    /// Core: where `prn`, `println` and `readline` read and write
    /// ([`Console`](crate::parts::Console)).
    Console,
}

impl Part {
    /// Every part, grouped by component in [`Component::ALL`] order.
    pub const ALL: [Part; 13] = [
        Part::Lexer,
        Part::Diagnostics,
        Part::IntFormat,
        Part::Escape,
        Part::Symbols,
        Part::ScopeMap,
        Part::Hasher,
        Part::StackGuard,
        Part::Observer,
        Part::Clock,
        Part::Files,
        Part::Segmenter,
        Part::Console,
    ];

    /// The component this is a part of.
    pub const fn component(self) -> Component {
        match self {
            Part::Lexer | Part::Diagnostics => Component::Reader,
            Part::IntFormat | Part::Escape => Component::Printer,
            Part::Symbols | Part::ScopeMap | Part::Hasher => Component::Env,
            Part::StackGuard | Part::Observer => Component::Evaluator,
            Part::Clock | Part::Files | Part::Segmenter | Part::Console => Component::Core,
        }
    }

    /// The stable identifier: the command-line flag, the name in a stack
    /// spec, and the directory under `comparisons/` for a crate that
    /// implements only this part. Never equal to a [`Component::slug`].
    pub const fn slug(self) -> &'static str {
        match self {
            Part::Lexer => "lexer",
            Part::Diagnostics => "diagnostics",
            Part::IntFormat => "int-format",
            Part::Escape => "escape",
            Part::Symbols => "symbols",
            Part::ScopeMap => "scope-map",
            Part::Hasher => "hasher",
            Part::StackGuard => "stack-guard",
            Part::Observer => "observer",
            Part::Clock => "clock",
            Part::Files => "files",
            Part::Segmenter => "segmenter",
            Part::Console => "console",
        }
    }

    /// A one-line description of what implementations of this part do.
    pub const fn description(self) -> &'static str {
        match self {
            Part::Lexer => "split source text into tokens",
            Part::Diagnostics => "show a syntax error in its source",
            Part::IntFormat => "integers to decimal digits",
            Part::Escape => "escape a string for readable printing",
            Part::Symbols => "turn a symbol into a map key",
            Part::ScopeMap => "the map behind one scope",
            Part::Hasher => "the hash function of a hashing scope map",
            Part::StackGuard => "what happens when evaluation recurses",
            Part::Observer => "watch each evaluation step",
            Part::Clock => "the time behind time-ms",
            Part::Files => "the files behind slurp",
            Part::Segmenter => "what counts as one character of a string",
            Part::Console => "where prn and readline write and read",
        }
    }
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.slug())
    }
}

/// Describes one implementation of a [`Part`], as
/// [`Implementation`](crate::Implementation) does for a whole component.
///
/// There is no step column: a part cannot run the mal test suite on its own,
/// and every part has to leave the component it is plugged into at the step
/// that component claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PartImplementation {
    /// Short name, unique within the part. `std` is the default.
    pub name: &'static str,
    /// Which part this implements.
    pub part: Part,
    /// The crates being compared. Empty if it only uses the standard library.
    pub crates: &'static [CrateRef],
    /// One line of qualitative notes for the table.
    pub notes: &'static str,
}

/// A type that is one implementation of a part: [`Row`](crate::Row) one level
/// down.
pub trait PartRow {
    /// This part's table entry.
    const PART: &'static PartImplementation;
}

/// Declare a part implementation's table entry and attach it to its type.
///
/// ```
/// use mal_traits::{CrateRef, PartRow, part_row};
///
/// struct ItoaFormat;
/// part_row! {
///     ItoaFormat: IntFormat, "itoa",
///     &[CrateRef::new("itoa", "1.0.18", "https://github.com/dtolnay/itoa")],
///     "itoa::Buffer on the stack"
/// }
/// assert_eq!(ItoaFormat::PART.name, "itoa");
/// ```
#[macro_export]
macro_rules! part_row {
    ($ty:ty: $part:ident, $name:literal, $crates:expr, $notes:literal $(,)?) => {
        impl $crate::PartRow for $ty {
            const PART: &'static $crate::PartImplementation = &$crate::PartImplementation {
                name: $name,
                part: $crate::Part::$part,
                crates: $crates,
                notes: $notes,
            };
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_unique_path_safe_and_distinct_from_components() {
        let slugs: Vec<&str> = Component::ALL
            .iter()
            .map(|c| c.slug())
            .chain(Part::ALL.iter().map(|p| p.slug()))
            .collect();
        for (i, slug) in slugs.iter().enumerate() {
            assert!(!slugs[..i].contains(slug), "duplicate slug {slug}");
            assert!(
                slug.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "slug {slug} is not path safe"
            );
        }
    }

    #[test]
    fn parts_are_grouped_by_component() {
        assert!(Part::ALL.is_sorted_by_key(|p| p.component()));
    }
}

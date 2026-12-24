//! The `string-interner` symbol table: symbols as indices into one buffer.

use std::cell::RefCell;
use std::rc::Rc;

use mal_traits::parts::Symbols;
use mal_traits::{CrateRef, part_row};
use string_interner::{DefaultStringInterner, DefaultSymbol};

/// Symbols as 32-bit keys into an interner that every clone shares.
#[derive(Debug, Clone, Default)]
pub struct InternedSymbols(Rc<RefCell<DefaultStringInterner>>);

part_row! {
    InternedSymbols: Symbols, "string-interner",
    &[CrateRef::new("string-interner", "0.20.0", "https://github.com/Robbepop/string-interner")],
    "u32 keys into one contiguous buffer; a lookup hashes the text once"
}

impl Symbols for InternedSymbols {
    type Key = DefaultSymbol;
    type Query = DefaultSymbol;

    fn key(&self, symbol: &str) -> DefaultSymbol {
        self.0.borrow_mut().get_or_intern(symbol)
    }

    fn query<R>(&self, symbol: &str, f: impl FnOnce(&DefaultSymbol) -> R) -> Option<R> {
        let key = self.0.borrow().get(symbol)?;
        Some(f(&key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_symbols::<InternedSymbols>();
    }
}

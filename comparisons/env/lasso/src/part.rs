//! `lasso` as a symbol table and nothing more: the `symbols` part.

use std::cell::RefCell;
use std::rc::Rc;

use lasso::{Rodeo, Spur};
use mal_traits::parts::Symbols;

/// Symbols as 32-bit keys into a [`Rodeo`] that every clone shares.
#[derive(Debug, Clone, Default)]
pub struct LassoSymbols(Rc<RefCell<Rodeo>>);

mal_traits::part_row! {
    LassoSymbols: Symbols, "lasso", crate::IMPLEMENTATION.crates,
    "u32 keys into a shared Rodeo; a lookup hashes the text once"
}

impl Symbols for LassoSymbols {
    type Key = Spur;
    type Query = Spur;

    fn key(&self, symbol: &str) -> Spur {
        self.0.borrow_mut().get_or_intern(symbol)
    }

    fn query<R>(&self, symbol: &str, f: impl FnOnce(&Spur) -> R) -> Option<R> {
        let key = self.0.borrow().get(symbol)?;
        Some(f(&key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_symbols::<LassoSymbols>();
    }
}

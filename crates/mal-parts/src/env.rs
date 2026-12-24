//! The environment assembled from parts, with the dependency-free keys, maps
//! and hasher.

use std::cell::RefCell;
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{BuildHasher, Hash};
use std::rc::Rc;

use mal_traits::parts::{HasherPart, ScopeKey, ScopeMap, ScopeMapPart, Symbols};
use mal_traits::{Component, Env, Implementation, Row, Step};

use mal_traits::part_row;

/// Table entry for [`PartsEnv`].
const IMPLEMENTATION: Implementation = Implementation {
    name: "parts",
    component: Component::Env,
    crates: &[],
    highest_step: Step::Mal,
    notes: "a chain of scopes; keys, map and hasher are parts (--symbols, --scope-map, --hasher)",
};

/// The chain of scopes every map-per-scope environment is, and nothing else:
/// how symbols become keys (`S`), which map holds a scope (`M`) and how it
/// hashes (`H`) are parts.
pub struct PartsEnv<
    V: Clone,
    S: Symbols = OwnedSymbols,
    M: ScopeMapPart = StdScope,
    H: HasherPart = SipHasher,
>(Rc<Scope<V, S, M, H>>);

/// The map a [`PartsEnv`] of these parts keeps in each scope.
type Bindings<V, S, M, H> =
    <M as ScopeMapPart>::Map<<S as Symbols>::Key, V, <H as HasherPart>::Build>;

struct Scope<V: Clone, S: Symbols, M: ScopeMapPart, H: HasherPart> {
    symbols: S,
    bindings: RefCell<Bindings<V, S, M, H>>,
    outer: Option<PartsEnv<V, S, M, H>>,
}

impl<V: Clone, S: Symbols, M: ScopeMapPart, H: HasherPart> PartsEnv<V, S, M, H> {
    /// An empty top-level environment.
    pub fn new() -> Self {
        Self::scope(S::default(), None)
    }

    fn scope(symbols: S, outer: Option<Self>) -> Self {
        Self(Rc::new(Scope {
            symbols,
            bindings: RefCell::default(),
            outer,
        }))
    }
}

impl<V: Clone, S: Symbols, M: ScopeMapPart, H: HasherPart> Default for PartsEnv<V, S, M, H> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: Clone, S: Symbols, M: ScopeMapPart, H: HasherPart> Clone for PartsEnv<V, S, M, H> {
    fn clone(&self) -> Self {
        Self(Rc::clone(&self.0))
    }
}

impl<V: Clone, S: Symbols, M: ScopeMapPart, H: HasherPart> fmt::Debug for PartsEnv<V, S, M, H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PartsEnv")
            .field("has_outer", &self.0.outer.is_some())
            .finish_non_exhaustive()
    }
}

impl<V: Clone, S: Symbols, M: ScopeMapPart, H: HasherPart> Row for PartsEnv<V, S, M, H> {
    const IMPLEMENTATION: &'static Implementation = &IMPLEMENTATION;
}

impl<V: Clone, S: Symbols, M: ScopeMapPart, H: HasherPart> Env for PartsEnv<V, S, M, H> {
    type Value = V;

    fn child(&self) -> Self {
        Self::scope(self.0.symbols.clone(), Some(self.clone()))
    }

    fn set(&self, symbol: &str, value: V) {
        let key = self.0.symbols.key(symbol);
        self.0.bindings.borrow_mut().insert(key, value);
    }

    fn set_shared(&self, symbol: &Rc<str>, value: V) {
        let key = self.0.symbols.key_shared(symbol);
        self.0.bindings.borrow_mut().insert(key, value);
    }

    fn get(&self, symbol: &str) -> Option<V> {
        self.0.symbols.query(symbol, |key| {
            let mut scope = &self.0;
            loop {
                if let Some(value) = scope.bindings.borrow().get(key) {
                    return Some(value.clone());
                }
                scope = &scope.outer.as_ref()?.0;
            }
        })?
    }
}

/// The `std` keys: each binding owns a copy of the symbol's text.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnedSymbols;

part_row! { OwnedSymbols: Symbols, "std", &[], "an owned String per binding" }

impl Symbols for OwnedSymbols {
    type Key = String;
    type Query = str;

    fn key(&self, symbol: &str) -> String {
        symbol.to_owned()
    }

    fn query<R>(&self, symbol: &str, f: impl FnOnce(&str) -> R) -> Option<R> {
        Some(f(symbol))
    }
}

/// Keys that share the text the value already holds, so binding a parameter
/// allocates nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct SharedSymbols;

part_row! {
    SharedSymbols: Symbols, "rc-str", &[],
    "Rc<str> shared with the value; binding a parameter does not allocate"
}

impl Symbols for SharedSymbols {
    type Key = Rc<str>;
    type Query = str;

    fn key(&self, symbol: &str) -> Rc<str> {
        symbol.into()
    }

    fn key_shared(&self, symbol: &Rc<str>) -> Rc<str> {
        Rc::clone(symbol)
    }

    fn query<R>(&self, symbol: &str, f: impl FnOnce(&str) -> R) -> Option<R> {
        Some(f(symbol))
    }
}

/// The `std` scope map: [`HashMap`].
#[derive(Debug, Clone, Copy)]
pub enum StdScope {}

part_row! { StdScope: ScopeMap, "std", &[], "std::collections::HashMap" }

impl ScopeMapPart for StdScope {
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> = StdMap<K, V, S>;
}

/// [`HashMap`] as a scope map.
#[derive(Debug, Clone)]
pub struct StdMap<K, V, S>(HashMap<K, V, S>);

impl<K, V, S: Default> Default for StdMap<K, V, S> {
    fn default() -> Self {
        Self(HashMap::default())
    }
}

impl<K: ScopeKey, V, S: BuildHasher + Default> ScopeMap<K, V> for StdMap<K, V, S> {
    fn insert(&mut self, key: K, value: V) {
        self.0.insert(key, value);
    }

    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Eq + Hash + Ord + ?Sized,
    {
        self.0.get(key)
    }
}

/// A [`BTreeMap`] per scope: comparisons instead of hashing.
#[derive(Debug, Clone, Copy)]
pub enum BTreeScope {}

part_row! { BTreeScope: ScopeMap, "btree", &[], "std::collections::BTreeMap; does not hash" }

impl ScopeMapPart for BTreeScope {
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> = BTreeScopeMap<K, V>;
}

/// [`BTreeMap`] as a scope map.
#[derive(Debug, Clone)]
pub struct BTreeScopeMap<K, V>(BTreeMap<K, V>);

impl<K, V> Default for BTreeScopeMap<K, V> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<K: ScopeKey, V> ScopeMap<K, V> for BTreeScopeMap<K, V> {
    fn insert(&mut self, key: K, value: V) {
        self.0.insert(key, value);
    }

    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: std::borrow::Borrow<Q>,
        Q: Eq + Hash + Ord + ?Sized,
    {
        self.0.get(key)
    }
}

/// The `std` hasher: `SipHash` with a random seed.
#[derive(Debug, Clone, Copy)]
pub enum SipHasher {}

part_row! { SipHasher: Hasher, "std", &[], "SipHash 1-3, randomly seeded" }

impl HasherPart for SipHasher {
    type Build = RandomState;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_types::Value;

    #[test]
    fn parts_conform() {
        mal_testkit::check_symbols::<OwnedSymbols>();
        mal_testkit::check_symbols::<SharedSymbols>();
        mal_testkit::check_scope_map::<StdScope>();
        mal_testkit::check_scope_map::<BTreeScope>();
        mal_testkit::check_env(PartsEnv::<Value>::new);
        mal_testkit::check_env(PartsEnv::<Value, SharedSymbols, BTreeScope>::new);
    }

    #[test]
    fn shared_symbols_share_the_text() {
        let env = PartsEnv::<i32, SharedSymbols>::new();
        let symbol: Rc<str> = "x".into();
        env.set_shared(&symbol, 1);
        assert_eq!(Rc::strong_count(&symbol), 2);
        assert_eq!(env.get("x"), Some(1));
    }
}

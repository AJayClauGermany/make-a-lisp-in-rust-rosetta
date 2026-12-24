//! Parts of the environment: keys, maps and hash functions.

use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash};
use std::rc::Rc;

/// What every scope map may ask of its keys. Hash maps use `Hash`, sorted
/// ones `Ord`, persistent ones `Clone`.
pub trait ScopeKey: Eq + Hash + Ord + Clone {}
impl<K: Eq + Hash + Ord + Clone> ScopeKey for K {}

/// How a symbol's text becomes the key its value is stored under.
///
/// Cloning gives another handle to the same table: every scope descended from
/// one root holds a clone, so an interner is shared by all of them.
pub trait Symbols: Clone + Default {
    /// The stored key.
    type Key: ScopeKey + Borrow<Self::Query>;
    /// What lookups compare with, so that looking up a text key does not have
    /// to build an owned one.
    type Query: Eq + Hash + Ord + ?Sized;

    /// The key to bind `symbol` under.
    fn key(&self, symbol: &str) -> Self::Key;

    /// The key for a symbol whose text is already shared. Override this if
    /// the key can reuse the allocation.
    fn key_shared(&self, symbol: &Rc<str>) -> Self::Key {
        self.key(symbol)
    }

    /// Call `f` with what to look `symbol` up by, or return `None` without
    /// calling it if the symbol is known never to have been bound.
    fn query<R>(&self, symbol: &str, f: impl FnOnce(&Self::Query) -> R) -> Option<R>;
}

/// The map behind one scope.
///
/// A scope only ever binds and looks up; it is never iterated and nothing is
/// ever removed, so nothing else is asked for.
pub trait ScopeMap<K, V>: Default {
    /// Bind `key`, replacing any existing binding.
    fn insert(&mut self, key: K, value: V);

    /// The value bound to `key`.
    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + Ord + ?Sized;
}

/// A scope-map implementation, named independently of its keys and values.
///
/// A map type is generic over what it stores, so the part is a family: a
/// marker type whose [`Map`](Self::Map) picks the member. Maps that do not
/// hash ignore `S`.
pub trait ScopeMapPart: 'static {
    /// The map from `K` to `V`, hashing with `S` if it hashes.
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default>: ScopeMap<K, V>;
}

/// A hash function, by way of the standard library's own seam for them.
///
/// The indirection through a marker type is only because `BuildHasher`
/// belongs to `std` and the hashers to their crates, so neither can carry a
/// [`PartRow`](crate::PartRow).
pub trait HasherPart: 'static {
    /// Builds the hasher.
    type Build: BuildHasher + Clone + Default;
}

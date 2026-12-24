//! `smallvec` as a scope's map and nothing more: the `scope-map` part.

use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash};

use mal_traits::parts::{ScopeKey, ScopeMap, ScopeMapPart};
use smallvec::SmallVec;

/// `smallvec` as the map behind a scope.
#[derive(Debug, Clone, Copy)]
pub enum SmallVecScope {}

mal_traits::part_row! {
    SmallVecScope: ScopeMap, "smallvec", crate::IMPLEMENTATION.crates,
    "linear scan over 8 inline pairs; does not hash"
}

impl ScopeMapPart for SmallVecScope {
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> = SmallVecMap<K, V>;
}

/// Key-value pairs in insertion order, the first eight stored inline.
#[derive(Debug, Clone)]
pub struct SmallVecMap<K, V>(SmallVec<[(K, V); 8]>);

impl<K, V> Default for SmallVecMap<K, V> {
    fn default() -> Self {
        Self(SmallVec::new())
    }
}

impl<K: ScopeKey, V> ScopeMap<K, V> for SmallVecMap<K, V> {
    fn insert(&mut self, key: K, value: V) {
        match self.0.iter_mut().find(|(k, _)| *k == key) {
            Some((_, slot)) => *slot = value,
            None => self.0.push((key, value)),
        }
    }

    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + Ord + ?Sized,
    {
        self.0
            .iter()
            .find(|(k, _)| k.borrow() == key)
            .map(|(_, v)| v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_scope_map::<SmallVecScope>();
    }
}

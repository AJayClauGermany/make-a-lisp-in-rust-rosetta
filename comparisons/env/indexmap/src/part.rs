//! `indexmap` as a scope's map and nothing more: the `scope-map` part.

use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash};

use indexmap::IndexMap;
use mal_traits::parts::{ScopeKey, ScopeMap, ScopeMapPart};

/// `indexmap` as the map behind a scope.
#[derive(Debug, Clone, Copy)]
pub enum IndexMapScope {}

mal_traits::part_row! {
    IndexMapScope: ScopeMap, "indexmap", crate::IMPLEMENTATION.crates,
    "entries in a Vec, indices in a hash table"
}

impl ScopeMapPart for IndexMapScope {
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> = IndexScopeMap<K, V, S>;
}

/// [`IndexMap`] as a scope map.
#[derive(Debug, Clone)]
pub struct IndexScopeMap<K, V, S>(IndexMap<K, V, S>);

impl<K, V, S: Default> Default for IndexScopeMap<K, V, S> {
    fn default() -> Self {
        Self(IndexMap::default())
    }
}

impl<K: ScopeKey, V, S: BuildHasher + Default> ScopeMap<K, V> for IndexScopeMap<K, V, S> {
    fn insert(&mut self, key: K, value: V) {
        self.0.insert(key, value);
    }

    fn get<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + Ord + ?Sized,
    {
        self.0.get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_scope_map::<IndexMapScope>();
    }
}

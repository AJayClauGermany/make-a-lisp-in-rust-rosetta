//! `imbl` as a scope's map and nothing more: the `scope-map` part.

use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash};

use imbl::GenericHashMap;
use imbl::shared_ptr::DefaultSharedPtr;
use mal_traits::parts::{ScopeKey, ScopeMap, ScopeMapPart};

/// `imbl` as the map behind a scope.
#[derive(Debug, Clone, Copy)]
pub enum ImblScope {}

mal_traits::part_row! {
    ImblScope: ScopeMap, "imbl", crate::IMPLEMENTATION.crates,
    "persistent hash trie (HAMT)"
}

impl ScopeMapPart for ImblScope {
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> = ImblMap<K, V, S>;
}

/// [`GenericHashMap`] as a scope map.
#[derive(Clone)]
pub struct ImblMap<K, V, S>(GenericHashMap<K, V, S, DefaultSharedPtr>);

impl<K, V, S: Default> Default for ImblMap<K, V, S> {
    fn default() -> Self {
        Self(GenericHashMap::default())
    }
}

impl<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> ScopeMap<K, V> for ImblMap<K, V, S> {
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
        mal_testkit::check_scope_map::<ImblScope>();
    }
}

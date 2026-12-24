//! `rpds` as a scope's map and nothing more: the `scope-map` part.

use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash};

use archery::RcK;
use mal_traits::parts::{ScopeKey, ScopeMap, ScopeMapPart};
use rpds::HashTrieMap;

/// `rpds` as the map behind a scope.
#[derive(Debug, Clone, Copy)]
pub enum RpdsScope {}

mal_traits::part_row! {
    RpdsScope: ScopeMap, "rpds", crate::IMPLEMENTATION.crates,
    "persistent hash trie (HashTrieMap), updated in place"
}

impl ScopeMapPart for RpdsScope {
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> = RpdsMap<K, V, S>;
}

/// [`HashTrieMap`] as a scope map.
#[derive(Clone)]
pub struct RpdsMap<K: Eq + Hash, V, S: BuildHasher + Clone>(HashTrieMap<K, V, RcK, S>);

impl<K: Eq + Hash, V, S: BuildHasher + Clone + Default> Default for RpdsMap<K, V, S> {
    fn default() -> Self {
        Self(HashTrieMap::default())
    }
}

impl<K: ScopeKey, V, S: BuildHasher + Clone + Default> ScopeMap<K, V> for RpdsMap<K, V, S> {
    fn insert(&mut self, key: K, value: V) {
        self.0.insert_mut(key, value);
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
        mal_testkit::check_scope_map::<RpdsScope>();
    }
}

//! `hashbrown` as a scope's map and nothing more: the `scope-map` part.

use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash};

use hashbrown::HashMap;
use mal_traits::parts::{ScopeKey, ScopeMap, ScopeMapPart};

/// `hashbrown` as the map behind a scope.
#[derive(Debug, Clone, Copy)]
pub enum HashbrownScope {}

mal_traits::part_row! {
    HashbrownScope: ScopeMap, "hashbrown", crate::IMPLEMENTATION.crates,
    "SwissTable without the std wrapper"
}

impl ScopeMapPart for HashbrownScope {
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> = HashbrownMap<K, V, S>;
}

/// [`HashMap`] as a scope map.
#[derive(Debug, Clone)]
pub struct HashbrownMap<K, V, S>(HashMap<K, V, S>);

impl<K, V, S: Default> Default for HashbrownMap<K, V, S> {
    fn default() -> Self {
        Self(HashMap::default())
    }
}

impl<K: ScopeKey, V, S: BuildHasher + Default> ScopeMap<K, V> for HashbrownMap<K, V, S> {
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
        mal_testkit::check_scope_map::<HashbrownScope>();
    }
}

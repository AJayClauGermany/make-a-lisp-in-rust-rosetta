//! The `litemap` scope map: pairs in a `Vec` sorted by key.

use std::borrow::Borrow;
use std::hash::{BuildHasher, Hash};

use litemap::LiteMap;
use mal_traits::CrateRef;
use mal_traits::parts::{ScopeKey, ScopeMap, ScopeMapPart};

/// `litemap` as the map behind a scope.
#[derive(Debug, Clone, Copy)]
pub enum LiteMapScope {}

mal_traits::part_row! {
    LiteMapScope: ScopeMap, "litemap", &[CrateRef::new("litemap", "0.8.3", "https://github.com/unicode-org/icu4x")],
    "sorted Vec, binary search; does not hash"
}

impl ScopeMapPart for LiteMapScope {
    type Map<K: ScopeKey, V: Clone, S: BuildHasher + Clone + Default> = LiteScopeMap<K, V>;
}

/// [`LiteMap`] as a scope map.
#[derive(Debug, Clone)]
pub struct LiteScopeMap<K, V>(LiteMap<K, V>);

impl<K, V> Default for LiteScopeMap<K, V> {
    fn default() -> Self {
        Self(LiteMap::new())
    }
}

impl<K: ScopeKey, V> ScopeMap<K, V> for LiteScopeMap<K, V> {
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
        mal_testkit::check_scope_map::<LiteMapScope>();
    }
}

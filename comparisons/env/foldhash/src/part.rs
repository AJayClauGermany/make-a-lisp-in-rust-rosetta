//! `foldhash` as a hash function and nothing more: the `hasher` part.

use mal_traits::parts::HasherPart;

/// Hashes keys with `foldhash`.
#[derive(Debug, Clone, Copy)]
pub enum FoldHasher {}

mal_traits::part_row! {
    FoldHasher: Hasher, "foldhash", crate::IMPLEMENTATION.crates,
    "folded multiply, randomly seeded"
}

impl HasherPart for FoldHasher {
    type Build = foldhash::fast::RandomState;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_parts::{OwnedSymbols, PartsEnv, StdScope};
    use mal_types::Value;

    #[test]
    fn conforms() {
        mal_testkit::check_env(PartsEnv::<Value, OwnedSymbols, StdScope, FoldHasher>::new);
    }
}

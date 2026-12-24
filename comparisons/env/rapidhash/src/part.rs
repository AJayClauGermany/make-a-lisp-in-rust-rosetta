//! `rapidhash` as a hash function and nothing more: the `hasher` part.

use mal_traits::parts::HasherPart;

/// Hashes keys with `rapidhash`.
#[derive(Debug, Clone, Copy)]
pub enum RapidHasher {}

mal_traits::part_row! {
    RapidHasher: Hasher, "rapidhash", crate::IMPLEMENTATION.crates,
    "rapidhash with one seed per process"
}

impl HasherPart for RapidHasher {
    type Build = rapidhash::fast::GlobalState;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_parts::{OwnedSymbols, PartsEnv, StdScope};
    use mal_types::Value;

    #[test]
    fn conforms() {
        mal_testkit::check_env(PartsEnv::<Value, OwnedSymbols, StdScope, RapidHasher>::new);
    }
}

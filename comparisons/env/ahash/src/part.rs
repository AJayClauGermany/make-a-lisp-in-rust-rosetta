//! `ahash` as a hash function and nothing more: the `hasher` part.

use mal_traits::parts::HasherPart;

/// Hashes keys with `ahash`.
#[derive(Debug, Clone, Copy)]
pub enum AHasher {}

mal_traits::part_row! {
    AHasher: Hasher, "ahash", crate::IMPLEMENTATION.crates,
    "AES rounds where the CPU has them, randomly seeded"
}

impl HasherPart for AHasher {
    type Build = ahash::RandomState;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_parts::{OwnedSymbols, PartsEnv, StdScope};
    use mal_types::Value;

    #[test]
    fn conforms() {
        mal_testkit::check_env(PartsEnv::<Value, OwnedSymbols, StdScope, AHasher>::new);
    }
}

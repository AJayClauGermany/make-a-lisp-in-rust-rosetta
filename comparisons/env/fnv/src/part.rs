//! `fnv` as a hash function and nothing more: the `hasher` part.

use mal_traits::parts::HasherPart;

/// Hashes keys with `fnv`.
#[derive(Debug, Clone, Copy)]
pub enum FnvHasher {}

mal_traits::part_row! {
    FnvHasher: Hasher, "fnv", crate::IMPLEMENTATION.crates,
    "FNV-1a: unseeded, one byte at a time"
}

impl HasherPart for FnvHasher {
    type Build = fnv::FnvBuildHasher;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_parts::{OwnedSymbols, PartsEnv, StdScope};
    use mal_types::Value;

    #[test]
    fn conforms() {
        mal_testkit::check_env(PartsEnv::<Value, OwnedSymbols, StdScope, FnvHasher>::new);
    }
}

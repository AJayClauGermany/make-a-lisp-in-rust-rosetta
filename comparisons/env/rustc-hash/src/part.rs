//! `rustc-hash` as a hash function and nothing more: the `hasher` part.

use mal_traits::parts::HasherPart;

/// Hashes keys with `rustc-hash`.
#[derive(Debug, Clone, Copy)]
pub enum FxHasher {}

mal_traits::part_row! {
    FxHasher: Hasher, "rustc-hash", crate::IMPLEMENTATION.crates,
    "FxHash: unseeded, a multiply per word"
}

impl HasherPart for FxHasher {
    type Build = rustc_hash::FxBuildHasher;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_parts::{OwnedSymbols, PartsEnv, StdScope};
    use mal_types::Value;

    #[test]
    fn conforms() {
        mal_testkit::check_env(PartsEnv::<Value, OwnedSymbols, StdScope, FxHasher>::new);
    }
}

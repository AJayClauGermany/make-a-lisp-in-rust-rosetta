//! The `xxhash-rust` hasher: XXH3 behind the `BuildHasher` seam.
//!
//! `Hasher` is a streaming interface, so XXH3 cannot use its fast path for
//! short inputs and sets up its full state for every symbol. That is the
//! finding this part is here to show.

use mal_traits::CrateRef;
use mal_traits::parts::HasherPart;

/// Hashes keys with `xxhash-rust`.
#[derive(Debug, Clone, Copy)]
pub enum Xxh3Hasher {}

mal_traits::part_row! {
    Xxh3Hasher: Hasher, "xxhash-rust", &[CrateRef::new("xxhash-rust", "0.8.21", "https://github.com/DoumanAsh/xxhash-rust")],
    "XXH3: built for long inputs, streamed through a large state"
}

impl HasherPart for Xxh3Hasher {
    type Build = xxhash_rust::xxh3::Xxh3DefaultBuilder;
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_parts::{OwnedSymbols, PartsEnv, StdScope};
    use mal_types::Value;

    #[test]
    fn conforms() {
        mal_testkit::check_env(PartsEnv::<Value, OwnedSymbols, StdScope, Xxh3Hasher>::new);
    }
}

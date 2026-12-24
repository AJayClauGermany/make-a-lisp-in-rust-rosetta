//! The `aho-corasick` escaper: one automaton for all three characters, driving
//! its own replacement loop.

use aho_corasick::AhoCorasick;
use mal_traits::parts::Escape;
use mal_traits::{CrateRef, part_row};

const SPECIAL: [&str; 3] = ["\"", "\\", "\n"];
const ESCAPED: [&str; 3] = ["\\\"", "\\\\", "\\n"];

/// Escapes by replacing the matches of an automaton built once.
#[derive(Debug, Clone)]
pub struct AhoCorasickEscape(AhoCorasick);

part_row! {
    AhoCorasickEscape: Escape, "aho-corasick",
    &[CrateRef::new("aho-corasick", "1.1.5", "https://github.com/BurntSushi/aho-corasick")],
    "replace_all_with over one automaton for all three characters"
}

impl Default for AhoCorasickEscape {
    fn default() -> Self {
        Self(AhoCorasick::new(SPECIAL).expect("three one-byte patterns fit any automaton"))
    }
}

impl Escape for AhoCorasickEscape {
    fn escape_into(&self, s: &str, out: &mut String) {
        self.0.replace_all_with(s, out, |found, _, out| {
            out.push_str(ESCAPED[found.pattern()]);
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_escape(&AhoCorasickEscape::default());
    }
}

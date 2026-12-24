//! `memchr` as an escaper and nothing more: the `escape` part.

use mal_traits::parts::Escape;

/// Escapes by copying the runs between `memchr3` hits.
#[derive(Debug, Clone, Copy, Default)]
pub struct MemchrEscape;

mal_traits::part_row! {
    MemchrEscape: Escape, "memchr", crate::IMPLEMENTATION.crates,
    "copies the runs between memchr3 hits"
}

impl Escape for MemchrEscape {
    fn escape_into(&self, s: &str, out: &mut String) {
        crate::escape_into(s, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_escape(&MemchrEscape);
    }
}

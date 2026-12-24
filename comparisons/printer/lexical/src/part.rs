//! `lexical` as an integer format and nothing more: the `int-format` part.

use lexical_write_integer::{FormattedSize, ToLexical};
use mal_traits::parts::IntFormat;

/// Formats integers with `lexical`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LexicalFormat;

mal_traits::part_row! {
    LexicalFormat: IntFormat, "lexical", crate::IMPLEMENTATION.crates,
    "lexical-write-integer into bytes, UTF-8 checked"
}

impl IntFormat for LexicalFormat {
    fn write_int(&self, i: i64, out: &mut String) {
        let mut buffer = [0u8; i64::FORMATTED_SIZE_DECIMAL];
        let digits = i.to_lexical(&mut buffer);
        // Decimal digits and a sign are always ASCII.
        out.push_str(std::str::from_utf8(digits).expect("ASCII digits"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_int_format(&LexicalFormat);
    }
}

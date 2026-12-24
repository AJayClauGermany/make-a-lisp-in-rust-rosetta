//! `ufmt` as an integer format and nothing more: the `int-format` part.

use mal_traits::parts::IntFormat;

/// Formats integers with `ufmt`.
#[derive(Debug, Clone, Copy, Default)]
pub struct UfmtFormat;

mal_traits::part_row! {
    UfmtFormat: IntFormat, "ufmt", crate::IMPLEMENTATION.crates,
    "ufmt::uwrite!, without core::fmt"
}

impl IntFormat for UfmtFormat {
    fn write_int(&self, i: i64, out: &mut String) {
        match ufmt::uwrite!(out, "{}", i) {
            Ok(()) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_int_format(&UfmtFormat);
    }
}

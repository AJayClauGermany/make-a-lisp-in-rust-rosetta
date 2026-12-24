//! The `numtoa` integer format: digits written backwards into a stack buffer.

use mal_traits::parts::IntFormat;
use mal_traits::{CrateRef, part_row};
use numtoa::NumToA;

/// Formats integers with `numtoa`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NumtoaFormat;

part_row! {
    NumtoaFormat: IntFormat, "numtoa",
    &[CrateRef::new("numtoa", "0.3.1", "https://codeberg.org/mmstick/numtoa")],
    "digits into the end of a stack buffer"
}

impl IntFormat for NumtoaFormat {
    fn write_int(&self, i: i64, out: &mut String) {
        // The longest is `i64::MIN`: a sign and 19 digits.
        let mut buffer = [0u8; 20];
        out.push_str(i.numtoa_str(10, &mut buffer));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_int_format(&NumtoaFormat);
    }
}

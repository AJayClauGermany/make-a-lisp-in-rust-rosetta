//! `itoa` as an integer format and nothing more: the `int-format` part.

use mal_traits::parts::IntFormat;

/// Formats integers with `itoa`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ItoaFormat;

mal_traits::part_row! {
    ItoaFormat: IntFormat, "itoa", crate::IMPLEMENTATION.crates,
    "itoa::Buffer on the stack"
}

impl IntFormat for ItoaFormat {
    fn write_int(&self, i: i64, out: &mut String) {
        out.push_str(itoa::Buffer::new().format(i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_int_format(&ItoaFormat);
    }
}

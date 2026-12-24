//! Parts of the printer: digits and escapes.

use std::rc::Rc;

/// Formats integers.
pub trait IntFormat {
    /// Append the decimal digits of `i`, with a leading `-` if negative.
    fn write_int(&self, i: i64, out: &mut String);
}

impl<T: IntFormat + ?Sized> IntFormat for Rc<T> {
    fn write_int(&self, i: i64, out: &mut String) {
        (**self).write_int(i, out);
    }
}

/// Escapes strings for readable printing.
pub trait Escape {
    /// Append `s` with `"`, `\` and newline as `\"`, `\\` and `\n`. The
    /// surrounding quotes are the printer's job.
    fn escape_into(&self, s: &str, out: &mut String);
}

impl<T: Escape + ?Sized> Escape for Rc<T> {
    fn escape_into(&self, s: &str, out: &mut String) {
        (**self).escape_into(s, out);
    }
}

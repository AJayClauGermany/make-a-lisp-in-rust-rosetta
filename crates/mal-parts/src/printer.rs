//! The printer assembled from parts, with the `std` integer formatting and
//! escaping.

use std::fmt::Write;

use mal_traits::parts::{Escape, IntFormat};
use mal_traits::{Component, Implementation, Printer, Row, Step};
use mal_types::Value;

use mal_traits::part_row;

/// Table entry for [`PartsPrinter`].
const IMPLEMENTATION: Implementation = Implementation {
    name: "parts",
    component: Component::Printer,
    crates: &[],
    highest_step: Step::Mal,
    notes: "structure only; integers and escaping are parts (--int-format, --escape)",
};

/// Walks a value and leaves the digits to an [`IntFormat`] and the escapes to
/// an [`Escape`].
#[derive(Debug, Clone, Default)]
pub struct PartsPrinter<I = StdIntFormat, X = CharEscape> {
    ints: I,
    escape: X,
}

impl<I, X> PartsPrinter<I, X> {
    /// Print integers with `ints` and escape strings with `escape`.
    pub const fn new(ints: I, escape: X) -> Self {
        Self { ints, escape }
    }
}

impl<I, X> Row for PartsPrinter<I, X> {
    const IMPLEMENTATION: &'static Implementation = &IMPLEMENTATION;
}

impl<I: IntFormat, X: Escape> Printer for PartsPrinter<I, X> {
    type Value = Value;

    fn pr_str_into(&self, value: &Value, print_readably: bool, out: &mut String) {
        match value {
            Value::Nil => out.push_str("nil"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Int(i) => self.ints.write_int(*i, out),
            Value::Str(s) => self.str(s, print_readably, out),
            Value::Symbol(s) => out.push_str(s),
            Value::Keyword(k) => {
                out.push(':');
                out.push_str(k);
            }
            Value::List(items, _) => self.seq(items, print_readably, '(', ')', out),
            Value::Vector(items, _) => self.seq(items, print_readably, '[', ']', out),
            Value::Map(map, _) => {
                out.push('{');
                for (i, (key, value)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    self.pr_str_into(&key.to_value(), print_readably, out);
                    out.push(' ');
                    self.pr_str_into(value, print_readably, out);
                }
                out.push('}');
            }
            Value::Builtin(_) | Value::Closure(_) => out.push_str("#<function>"),
            Value::Atom(cell) => {
                out.push_str("(atom ");
                self.pr_str_into(&cell.borrow(), print_readably, out);
                out.push(')');
            }
        }
    }
}

impl<I: IntFormat, X: Escape> PartsPrinter<I, X> {
    fn str(&self, s: &str, print_readably: bool, out: &mut String) {
        if print_readably {
            out.push('"');
            self.escape.escape_into(s, out);
            out.push('"');
        } else {
            out.push_str(s);
        }
    }

    fn seq(
        &self,
        items: &[Value],
        print_readably: bool,
        open: char,
        close: char,
        out: &mut String,
    ) {
        out.push(open);
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            self.pr_str_into(item, print_readably, out);
        }
        out.push(close);
    }
}

/// The `std` integer format: `Display`.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdIntFormat;

part_row! { StdIntFormat: IntFormat, "std", &[], "write! through Display" }

impl IntFormat for StdIntFormat {
    fn write_int(&self, i: i64, out: &mut String) {
        // Writing to a String cannot fail.
        let _ = write!(out, "{i}");
    }
}

/// The `std` escaping: one character at a time.
#[derive(Debug, Clone, Copy, Default)]
pub struct CharEscape;

part_row! { CharEscape: Escape, "std", &[], "one character at a time" }

impl Escape for CharEscape {
    fn escape_into(&self, s: &str, out: &mut String) {
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_conform() {
        mal_testkit::check_int_format(&StdIntFormat);
        mal_testkit::check_escape(&CharEscape);
        mal_testkit::check_printer(&PartsPrinter::<StdIntFormat, CharEscape>::default());
    }
}

//! The reader: text in, values out.

use std::rc::Rc;

/// The result of reading one top-level form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOutcome<V> {
    /// A complete form was read.
    Form(V),
    /// The input contained only whitespace and comments.
    ///
    /// The mal test suite expects the REPL to print nothing in this case
    /// rather than treating it as an error.
    Empty,
}

/// What every reader's error can say about itself.
///
/// The mal test suite only looks for the word `EOF` in the message. This is
/// the same distinction as a method, so a REPL can ask for another line
/// instead of matching text, together with the position a
/// [`Diagnostics`](crate::parts::Diagnostics) needs to point at the error.
///
/// Implementations own what they need: a reader's error cannot borrow the
/// input it came from.
pub trait ReaderError: std::error::Error {
    /// Whether the input is a prefix of something readable: it ended inside a
    /// list, vector, map or string, or after a reader macro. The message then
    /// mentions `EOF`, `end of input` or `unbalanced`.
    fn is_incomplete(&self) -> bool;

    /// The byte offset into the input at which reading failed, if the reader
    /// knows it. Always a character boundary, and at most the input's length.
    fn offset(&self) -> Option<usize> {
        None
    }

    /// Where in `source`, the input this error came from, to point at: the
    /// [`offset`](Self::offset), or the end of an incomplete input.
    fn position_in(&self, source: &str) -> Option<usize> {
        self.offset()
            .or_else(|| self.is_incomplete().then_some(source.len()))
    }
}

/// Parses mal source text into values.
///
/// This is the `reader.qx` module of the mal guide: tokenising on the mal
/// token grammar and building lists, vectors, hash-maps and atoms, including
/// the reader macros (`'`, `` ` ``, `~`, `~@`, `@`, `^`).
///
/// Implementations are compared on parse speed, build time, binary-size
/// overhead and how much of the grammar they express directly.
pub trait Reader {
    /// The value representation this reader produces.
    type Value;
    /// Reported for unbalanced delimiters, bad escapes and similar.
    type Error: ReaderError;

    /// Read a single top-level form from `input`.
    ///
    /// Equivalent to the guide's `read_str`. Trailing input after the first
    /// form is ignored, matching the reference implementations.
    ///
    /// Takes `&self`, so that one reader can be shared by the REPL and the
    /// `read-string` built-in, which run nested in each other.
    fn read_str(&self, input: &str) -> Result<ReadOutcome<Self::Value>, Self::Error>;
}

impl<T: Reader + ?Sized> Reader for Rc<T> {
    type Value = T::Value;
    type Error = T::Error;

    fn read_str(&self, input: &str) -> Result<ReadOutcome<T::Value>, T::Error> {
        (**self).read_str(input)
    }
}

//! Parts of the reader: lexing, building values, and showing errors.

use std::rc::Rc;

use crate::ReaderError;

/// The kinds of token in mal's grammar.
///
/// Literals are not told apart: `nil`, `12`, `:kw` and `abc` are all
/// [`Atom`](Self::Atom)s, because which one a token is depends on its text
/// and not on where it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// `(`
    OpenList,
    /// `)`
    CloseList,
    /// `[`
    OpenVector,
    /// `]`
    CloseVector,
    /// `{`
    OpenMap,
    /// `}`
    CloseMap,
    /// `'`
    Quote,
    /// `` ` ``
    Quasiquote,
    /// `~`
    Unquote,
    /// `~@`
    SpliceUnquote,
    /// `@`
    Deref,
    /// `^`
    Meta,
    /// A string literal, quotes included, escapes not yet resolved.
    Str,
    /// Anything else: a number, keyword, symbol, `nil`, `true` or `false`.
    Atom,
}

/// A token: its kind and where it is, as byte offsets into the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Token {
    /// What it is.
    pub kind: TokenKind,
    /// Offset of its first byte.
    pub start: usize,
    /// Offset just past its last byte.
    pub end: usize,
}

/// The one thing a mal lexer can reject: a string literal that is never
/// closed. Every other character starts some token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// Offset of the opening quote.
    pub start: usize,
}

/// Splits source text into [`Token`]s.
///
/// The lexer is asked for one token at a time rather than for all of them,
/// because a reader stops at the end of the first form and must not fail on
/// anything after it.
pub trait Lexer {
    /// The first token at or after byte `from`, skipping whitespace, commas
    /// and comments, or `None` if there is none.
    ///
    /// `from` is 0 or the `end` of an earlier token of the same `input`.
    fn next_token(&self, input: &str, from: usize) -> Result<Option<Token>, LexError>;
}

impl<T: Lexer + ?Sized> Lexer for Rc<T> {
    fn next_token(&self, input: &str, from: usize) -> Result<Option<Token>, LexError> {
        (**self).next_token(input, from)
    }
}

/// Builds the values a reader produces.
///
/// The seam between parsing and the value representation: a reader written
/// against a builder can feed an evaluator that keeps its values in an `Arc`,
/// an arena or a garbage-collected heap, without knowing which.
pub trait Builder {
    /// The value representation being built.
    type Value;

    /// `nil`.
    fn nil(&self) -> Self::Value;
    /// `true` or `false`.
    fn bool(&self, b: bool) -> Self::Value;
    /// An integer.
    fn int(&self, i: i64) -> Self::Value;
    /// A string, with its escapes resolved.
    fn string(&self, s: &str) -> Self::Value;
    /// A symbol.
    fn symbol(&self, name: &str) -> Self::Value;
    /// A keyword, given without its colon.
    fn keyword(&self, name: &str) -> Self::Value;
    /// A list.
    fn list(&self, items: Vec<Self::Value>) -> Self::Value;
    /// A vector.
    fn vector(&self, items: Vec<Self::Value>) -> Self::Value;
    /// A hash-map from alternating keys and values, or why it is not one.
    fn map(&self, items: Vec<Self::Value>) -> Result<Self::Value, String>;
}

/// Turns a reader's error into what the user sees.
///
/// This is not in the mal guide. It is what [`ReaderError::offset`] makes
/// possible, and a job several crates specialise in.
pub trait Diagnostics {
    /// Describe `error`, which came from reading `source`.
    ///
    /// The result contains the error's own message, since that is what the
    /// mal test suite looks for. It has no trailing newline.
    fn render(&self, source: &str, error: &dyn ReaderError) -> String;
}

impl<T: Diagnostics + ?Sized> Diagnostics for Rc<T> {
    fn render(&self, source: &str, error: &dyn ReaderError) -> String {
        (**self).render(source, error)
    }
}

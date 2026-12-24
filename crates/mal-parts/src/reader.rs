//! The reader assembled from parts, with the hand-written lexer and the
//! dependency-free diagnostics.

use std::fmt;

use mal_traits::parts::{Builder, Diagnostics, LexError, Lexer, Token, TokenKind};
use mal_traits::{Component, Implementation, ReadOutcome, Reader, ReaderError, Row, Step};
use mal_types::Value;

use mal_traits::part_row;

/// Table entry for [`PartsReader`].
const IMPLEMENTATION: Implementation = Implementation {
    name: "parts",
    component: Component::Reader,
    crates: &[],
    highest_step: Step::Mal,
    notes: "recursive descent over any Lexer part, building through a Builder; --lexer picks one",
};

/// A recursive-descent parser over any [`Lexer`], producing whatever its
/// [`Builder`] builds.
#[derive(Debug, Clone, Default)]
pub struct PartsReader<L = StdLexer, B = SharedBuilder> {
    lexer: L,
    builder: B,
}

impl<L, B> PartsReader<L, B> {
    /// Parse the tokens of `lexer` into the values of `builder`.
    pub const fn new(lexer: L, builder: B) -> Self {
        Self { lexer, builder }
    }
}

impl<L, B> Row for PartsReader<L, B> {
    const IMPLEMENTATION: &'static Implementation = &IMPLEMENTATION;
}

impl<L: Lexer, B: Builder> Reader for PartsReader<L, B> {
    type Value = B::Value;
    type Error = ReadError;

    fn read_str(&self, input: &str) -> Result<ReadOutcome<B::Value>, ReadError> {
        let mut parser = Parser {
            lexer: &self.lexer,
            builder: &self.builder,
            input,
            pos: 0,
        };
        match parser.next()? {
            None => Ok(ReadOutcome::Empty),
            Some(token) => parser.form(token).map(ReadOutcome::Form),
        }
    }
}

/// Why a form could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// Input ended inside a list, vector, map or string, or after a reader
    /// macro.
    UnexpectedEof {
        /// What the reader was waiting for.
        expected: &'static str,
        /// The length of the input.
        offset: usize,
    },
    /// A closing delimiter with no matching opener.
    UnexpectedClose {
        /// The delimiter.
        close: char,
        /// Where it is.
        offset: usize,
    },
    /// A hash-map literal with an odd number of forms or a bad key.
    BadMap {
        /// What is wrong with it.
        message: String,
        /// Where the map starts.
        offset: usize,
    },
    /// An integer literal that does not fit in 64 bits.
    IntegerOverflow {
        /// The literal.
        token: String,
        /// Where it is.
        offset: usize,
    },
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::UnexpectedEof { expected, .. } => {
                write!(f, "unbalanced input: expected {expected}, got EOF")
            }
            ReadError::UnexpectedClose { close, .. } => write!(f, "unexpected '{close}'"),
            ReadError::BadMap { message, .. } => f.write_str(message),
            ReadError::IntegerOverflow { token, .. } => write!(f, "integer out of range: {token}"),
        }
    }
}

impl std::error::Error for ReadError {}

impl ReaderError for ReadError {
    fn is_incomplete(&self) -> bool {
        matches!(self, ReadError::UnexpectedEof { .. })
    }

    fn offset(&self) -> Option<usize> {
        match self {
            ReadError::UnexpectedEof { offset, .. }
            | ReadError::UnexpectedClose { offset, .. }
            | ReadError::BadMap { offset, .. }
            | ReadError::IntegerOverflow { offset, .. } => Some(*offset),
        }
    }
}

struct Parser<'a, L, B> {
    lexer: &'a L,
    builder: &'a B,
    input: &'a str,
    pos: usize,
}

impl<L: Lexer, B: Builder> Parser<'_, L, B> {
    fn next(&mut self) -> Result<Option<Token>, ReadError> {
        match self.lexer.next_token(self.input, self.pos) {
            Ok(token) => {
                if let Some(token) = token {
                    self.pos = token.end;
                }
                Ok(token)
            }
            Err(LexError { .. }) => Err(self.eof("'\"'")),
        }
    }

    fn eof(&self, expected: &'static str) -> ReadError {
        ReadError::UnexpectedEof {
            expected,
            offset: self.input.len(),
        }
    }

    /// The form that starts with `token`.
    fn form(&mut self, token: Token) -> Result<B::Value, ReadError> {
        let build = self.builder;
        let text = &self.input[token.start..token.end];
        Ok(match token.kind {
            TokenKind::OpenList => build.list(self.seq(TokenKind::CloseList, "')'")?),
            TokenKind::OpenVector => build.vector(self.seq(TokenKind::CloseVector, "']'")?),
            TokenKind::OpenMap => {
                let items = self.seq(TokenKind::CloseMap, "'}'")?;
                build.map(items).map_err(|message| ReadError::BadMap {
                    message,
                    offset: token.start,
                })?
            }
            TokenKind::CloseList | TokenKind::CloseVector | TokenKind::CloseMap => {
                return Err(ReadError::UnexpectedClose {
                    close: match token.kind {
                        TokenKind::CloseList => ')',
                        TokenKind::CloseVector => ']',
                        _ => '}',
                    },
                    offset: token.start,
                });
            }
            TokenKind::Quote => self.wrap("quote")?,
            TokenKind::Quasiquote => self.wrap("quasiquote")?,
            TokenKind::Unquote => self.wrap("unquote")?,
            TokenKind::SpliceUnquote => self.wrap("splice-unquote")?,
            TokenKind::Deref => self.wrap("deref")?,
            TokenKind::Meta => {
                let meta = self.next_form()?;
                let form = self.next_form()?;
                build.list(vec![build.symbol("with-meta"), form, meta])
            }
            TokenKind::Str => build.string(&unescape(&text[1..text.len() - 1])),
            TokenKind::Atom => self.atom(text, token.start)?,
        })
    }

    fn next_form(&mut self) -> Result<B::Value, ReadError> {
        match self.next()? {
            Some(token) => self.form(token),
            None => Err(self.eof("a form")),
        }
    }

    fn seq(
        &mut self,
        close: TokenKind,
        expected: &'static str,
    ) -> Result<Vec<B::Value>, ReadError> {
        let mut items = Vec::new();
        loop {
            match self.next()? {
                None => return Err(self.eof(expected)),
                Some(token) if token.kind == close => return Ok(items),
                Some(token) => items.push(self.form(token)?),
            }
        }
    }

    fn wrap(&mut self, name: &str) -> Result<B::Value, ReadError> {
        let form = self.next_form()?;
        Ok(self.builder.list(vec![self.builder.symbol(name), form]))
    }

    fn atom(&self, text: &str, offset: usize) -> Result<B::Value, ReadError> {
        let build = self.builder;
        Ok(match text {
            "nil" => build.nil(),
            "true" => build.bool(true),
            "false" => build.bool(false),
            _ if is_integer(text) => {
                build.int(text.parse().map_err(|_| ReadError::IntegerOverflow {
                    token: text.to_owned(),
                    offset,
                })?)
            }
            _ => match text.strip_prefix(':') {
                Some(keyword) => build.keyword(keyword),
                None => build.symbol(text),
            },
        })
    }
}

/// `-?[0-9]+`
fn is_integer(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Resolve escapes: `\n` is a newline, and any other escaped character
/// stands for itself.
fn unescape(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

/// Builds the shared [`Value`] type.
#[derive(Debug, Clone, Copy, Default)]
pub struct SharedBuilder;

impl Builder for SharedBuilder {
    type Value = Value;

    fn nil(&self) -> Value {
        Value::Nil
    }
    fn bool(&self, b: bool) -> Value {
        Value::Bool(b)
    }
    fn int(&self, i: i64) -> Value {
        Value::Int(i)
    }
    fn string(&self, s: &str) -> Value {
        Value::string(s)
    }
    fn symbol(&self, name: &str) -> Value {
        Value::symbol(name)
    }
    fn keyword(&self, name: &str) -> Value {
        Value::keyword(name)
    }
    fn list(&self, items: Vec<Value>) -> Value {
        Value::list(items)
    }
    fn vector(&self, items: Vec<Value>) -> Value {
        Value::vector(items)
    }
    fn map(&self, items: Vec<Value>) -> Result<Value, String> {
        Value::map_from_pairs(items).map_err(|e| e.to_string())
    }
}

/// The `std` lexer: one pass over the characters, by hand.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdLexer;

part_row! {
    StdLexer: Lexer, "std", &[],
    "hand-written, one character at a time"
}

/// Characters that end a symbol, number or keyword.
fn is_delimiter(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '[' | ']' | '{' | '}' | '(' | ')' | '\'' | '"' | '`' | ',' | ';'
        )
}

/// The offset of the first character at or after `from` that is not
/// whitespace, a comma or part of a comment.
fn skip_trivia(input: &str, from: usize) -> usize {
    let mut rest = &input[from..];
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if !rest.starts_with(';') {
            return input.len() - rest.len();
        }
        rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
    }
}

impl Lexer for StdLexer {
    fn next_token(&self, input: &str, from: usize) -> Result<Option<Token>, LexError> {
        let start = skip_trivia(input, from);
        let rest = &input[start..];
        let mut chars = rest.chars();
        let Some(first) = chars.next() else {
            return Ok(None);
        };
        let (kind, len) = match first {
            '(' => (TokenKind::OpenList, 1),
            ')' => (TokenKind::CloseList, 1),
            '[' => (TokenKind::OpenVector, 1),
            ']' => (TokenKind::CloseVector, 1),
            '{' => (TokenKind::OpenMap, 1),
            '}' => (TokenKind::CloseMap, 1),
            '\'' => (TokenKind::Quote, 1),
            '`' => (TokenKind::Quasiquote, 1),
            '~' if chars.next() == Some('@') => (TokenKind::SpliceUnquote, 2),
            '~' => (TokenKind::Unquote, 1),
            '@' => (TokenKind::Deref, 1),
            '^' => (TokenKind::Meta, 1),
            '"' => (TokenKind::Str, string_len(rest).ok_or(LexError { start })?),
            _ => (
                TokenKind::Atom,
                rest.find(is_delimiter).unwrap_or(rest.len()),
            ),
        };
        Ok(Some(Token {
            kind,
            start,
            end: start + len,
        }))
    }
}

/// The length of the string literal `s` starts with, quotes included.
fn string_len(s: &str) -> Option<usize> {
    let mut chars = s.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some(i + 1),
            '\\' => {
                chars.next();
            }
            _ => {}
        }
    }
    None
}

/// The `std` diagnostics: the error's own message and nothing else.
#[derive(Debug, Clone, Copy, Default)]
pub struct MessageDiagnostics;

part_row! {
    MessageDiagnostics: Diagnostics, "std", &[],
    "the error's message on its own"
}

impl Diagnostics for MessageDiagnostics {
    fn render(&self, _source: &str, error: &dyn ReaderError) -> String {
        error.to_string()
    }
}

/// The message, then the offending line with a caret under the position.
#[derive(Debug, Clone, Copy, Default)]
pub struct CaretDiagnostics;

part_row! {
    CaretDiagnostics: Diagnostics, "caret", &[],
    "hand-written: line, column and a caret under the source line"
}

impl Diagnostics for CaretDiagnostics {
    fn render(&self, source: &str, error: &dyn ReaderError) -> String {
        let Some(offset) = error.position_in(source) else {
            return error.to_string();
        };
        let before = &source[..offset];
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let line_no = before.matches('\n').count() + 1;
        let line = source[line_start..].lines().next().unwrap_or_default();
        let column = source[line_start..offset].chars().count();
        let gutter = format!("{line_no} | ");
        format!(
            "{error}\n{gutter}{line}\n{:width$}^",
            "",
            width = gutter.len() + column
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn std_lexer_conforms() {
        mal_testkit::check_lexer(&StdLexer);
    }

    #[test]
    fn reader_conforms() {
        mal_testkit::check_reader(PartsReader::<StdLexer, SharedBuilder>::default);
    }

    #[test]
    fn diagnostics_conform() {
        mal_testkit::check_diagnostics(&MessageDiagnostics);
        mal_testkit::check_diagnostics(&CaretDiagnostics);
    }

    #[test]
    fn errors_know_where_they_are() {
        let reader = PartsReader::<StdLexer, SharedBuilder>::default();
        let offset = |s: &str| reader.read_str(s).unwrap_err().offset();
        assert_eq!(offset("(1 [2"), Some(5));
        assert_eq!(offset("(1 ])"), Some(3));
        assert_eq!(offset("(1 {:a})"), Some(3));
        assert_eq!(offset("(ä 99999999999999999999)"), Some(4));
    }

    #[test]
    fn caret_points_at_the_line_and_column() {
        let source = "(a\n ä ])";
        let error = PartsReader::<StdLexer, SharedBuilder>::default()
            .read_str(source)
            .unwrap_err();
        assert_eq!(
            CaretDiagnostics.render(source, &error),
            "unexpected ']'\n2 |  ä ])\n       ^"
        );
    }

    /// The parser knows nothing about the shared value type: a builder that
    /// counts nodes is as good.
    #[test]
    fn any_builder_will_do() {
        struct CountNodes;
        impl Builder for CountNodes {
            type Value = usize;
            fn nil(&self) -> usize {
                1
            }
            fn bool(&self, _: bool) -> usize {
                1
            }
            fn int(&self, _: i64) -> usize {
                1
            }
            fn string(&self, _: &str) -> usize {
                1
            }
            fn symbol(&self, _: &str) -> usize {
                1
            }
            fn keyword(&self, _: &str) -> usize {
                1
            }
            fn list(&self, items: Vec<usize>) -> usize {
                1 + items.iter().sum::<usize>()
            }
            fn vector(&self, items: Vec<usize>) -> usize {
                self.list(items)
            }
            fn map(&self, items: Vec<usize>) -> Result<usize, String> {
                Ok(self.list(items))
            }
        }
        let reader = PartsReader::new(StdLexer, CountNodes);
        assert_eq!(
            reader.read_str("(+ 1 [2 'x] {:a nil})"),
            Ok(ReadOutcome::Form(11))
        );
    }
}

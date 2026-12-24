//! logos as a lexer and nothing more: the `lexer` part.
//!
//! [`LogosReader`](crate::LogosReader)'s token enum parses literals while it
//! lexes, which is logos at its best but bakes in what a literal becomes.
//! This one only says what kind of token was matched and where, so that any
//! parser can sit on top.

use logos::Logos;
use mal_traits::parts::{LexError, Lexer, Token, TokenKind};

/// Splits mal source with a logos-generated state machine.
#[derive(Debug, Clone, Copy, Default)]
pub struct LogosLexer;

mal_traits::part_row! {
    LogosLexer: Lexer, "logos", crate::IMPLEMENTATION.crates,
    "#[derive(Logos)] state machine, restarted at each token's offset"
}

#[derive(Logos, Debug, Clone, Copy, PartialEq)]
#[logos(skip r"[\s,]+")]
#[logos(skip(r";[^\n]*", allow_greedy = true))]
enum Raw {
    #[token("(")]
    OpenList,
    #[token(")")]
    CloseList,
    #[token("[")]
    OpenVector,
    #[token("]")]
    CloseVector,
    #[token("{")]
    OpenMap,
    #[token("}")]
    CloseMap,
    #[token("'")]
    Quote,
    #[token("`")]
    Quasiquote,
    #[token("~")]
    Unquote,
    #[token("~@")]
    SpliceUnquote,
    #[token("@")]
    Deref,
    #[token("^")]
    Meta,
    #[regex(r#""(?:[^"\\]|\\(?s:.))*""#)]
    Str,
    #[regex(r#"[^\s\[\]{}()'"`,;~^@][^\s\[\]{}()'"`,;]*"#)]
    Atom,
}

impl From<Raw> for TokenKind {
    fn from(raw: Raw) -> Self {
        match raw {
            Raw::OpenList => TokenKind::OpenList,
            Raw::CloseList => TokenKind::CloseList,
            Raw::OpenVector => TokenKind::OpenVector,
            Raw::CloseVector => TokenKind::CloseVector,
            Raw::OpenMap => TokenKind::OpenMap,
            Raw::CloseMap => TokenKind::CloseMap,
            Raw::Quote => TokenKind::Quote,
            Raw::Quasiquote => TokenKind::Quasiquote,
            Raw::Unquote => TokenKind::Unquote,
            Raw::SpliceUnquote => TokenKind::SpliceUnquote,
            Raw::Deref => TokenKind::Deref,
            Raw::Meta => TokenKind::Meta,
            Raw::Str => TokenKind::Str,
            Raw::Atom => TokenKind::Atom,
        }
    }
}

impl Lexer for LogosLexer {
    fn next_token(&self, input: &str, from: usize) -> Result<Option<Token>, LexError> {
        let mut lexer = Raw::lexer(&input[from..]);
        let kind = lexer.next();
        let span = lexer.span();
        let start = from + span.start;
        match kind {
            None => Ok(None),
            Some(Ok(raw)) => Ok(Some(Token {
                kind: raw.into(),
                start,
                end: from + span.end,
            })),
            // Every character starts some token, so only a string that is
            // never closed matches nothing.
            Some(Err(())) => Err(LexError { start }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_lexer(&LogosLexer);
    }
}

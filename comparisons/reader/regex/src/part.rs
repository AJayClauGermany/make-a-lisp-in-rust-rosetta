//! The guide's tokenizer regex on its own: the `lexer` part.

use std::sync::LazyLock;

use mal_traits::parts::{LexError, Lexer, Token, TokenKind};
use regex::Regex;

/// Splits mal source with one regular expression.
#[derive(Debug, Clone, Copy, Default)]
pub struct RegexLexer;

mal_traits::part_row! {
    RegexLexer: Lexer, "regex", crate::IMPLEMENTATION.crates,
    "the guide's tokenizer regex, anchored, once per token"
}

/// The guide's tokenizer, except that it is anchored, skips comments along
/// with the rest of the trivia, and lets `\` in a string escape a newline.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^(?:[\s,]|;[^\n]*(?:\n|$))*(~@|[\[\]{}()'`~^@]|"(?:\\(?s:.)|[^\\"])*"?|[^\s\[\]{}('"`,;)]+)"#,
    )
    .expect("tokenizer regex is valid")
});

impl Lexer for RegexLexer {
    fn next_token(&self, input: &str, from: usize) -> Result<Option<Token>, LexError> {
        let Some(found) = TOKEN.captures(&input[from..]).and_then(|c| c.get(1)) else {
            return Ok(None);
        };
        let text = found.as_str();
        let start = from + found.start();
        let kind = match text {
            "(" => TokenKind::OpenList,
            ")" => TokenKind::CloseList,
            "[" => TokenKind::OpenVector,
            "]" => TokenKind::CloseVector,
            "{" => TokenKind::OpenMap,
            "}" => TokenKind::CloseMap,
            "'" => TokenKind::Quote,
            "`" => TokenKind::Quasiquote,
            "~" => TokenKind::Unquote,
            "~@" => TokenKind::SpliceUnquote,
            "@" => TokenKind::Deref,
            "^" => TokenKind::Meta,
            _ if text.starts_with('"') => {
                if !is_closed(text) {
                    return Err(LexError { start });
                }
                TokenKind::Str
            }
            _ => TokenKind::Atom,
        };
        Ok(Some(Token {
            kind,
            start,
            end: from + found.end(),
        }))
    }
}

/// Whether a string token has its closing quote. The guide's `"?` makes it
/// optional so that an unterminated string is still one token; the quote at
/// the end closes it unless it is the opening one or escaped.
fn is_closed(text: &str) -> bool {
    text.len() > 1
        && text
            .strip_suffix('"')
            .is_some_and(|body| (body.len() - body.trim_end_matches('\\').len()) % 2 == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_lexer(&RegexLexer);
    }
}

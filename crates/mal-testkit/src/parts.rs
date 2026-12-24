//! Checks for the parts below the components.

use std::collections::hash_map::RandomState;
use std::fmt;
use std::rc::Rc;

use mal_traits::ReaderError;
use mal_traits::parts::{
    Clock, Diagnostics, Escape, Files, IntFormat, LexError, Lexer, ScopeMap, ScopeMapPart,
    Segmenter, StackGuard, Symbols, Token, TokenKind,
};

/// Inputs and the tokens they split into, as kind and text.
fn lexer_cases() -> Vec<(&'static str, Vec<(TokenKind, &'static str)>)> {
    use TokenKind as T;
    vec![
        ("", vec![]),
        (" ,\t\n , ", vec![]),
        ("; only a comment", vec![]),
        ("; a\n ;; b\n x ; c", vec![(T::Atom, "x")]),
        // Only a newline ends a comment.
        (";a\r1\n2", vec![(T::Atom, "2")]),
        (
            "()[]{}",
            vec![
                (T::OpenList, "("),
                (T::CloseList, ")"),
                (T::OpenVector, "["),
                (T::CloseVector, "]"),
                (T::OpenMap, "{"),
                (T::CloseMap, "}"),
            ],
        ),
        (
            "'a `b ~c ~@d @e ^f",
            vec![
                (T::Quote, "'"),
                (T::Atom, "a"),
                (T::Quasiquote, "`"),
                (T::Atom, "b"),
                (T::Unquote, "~"),
                (T::Atom, "c"),
                (T::SpliceUnquote, "~@"),
                (T::Atom, "d"),
                (T::Deref, "@"),
                (T::Atom, "e"),
                (T::Meta, "^"),
                (T::Atom, "f"),
            ],
        ),
        // Reader macro characters only count at the start of a token.
        ("a~b@c^d", vec![(T::Atom, "a~b@c^d")]),
        (
            "nil -12 :kw a:b ->> ä→",
            vec![
                (T::Atom, "nil"),
                (T::Atom, "-12"),
                (T::Atom, ":kw"),
                (T::Atom, "a:b"),
                (T::Atom, "->>"),
                (T::Atom, "ä→"),
            ],
        ),
        (
            "a(b)c'd\"e\"f;g",
            vec![
                (T::Atom, "a"),
                (T::OpenList, "("),
                (T::Atom, "b"),
                (T::CloseList, ")"),
                (T::Atom, "c"),
                (T::Quote, "'"),
                (T::Atom, "d"),
                (T::Str, "\"e\""),
                (T::Atom, "f"),
            ],
        ),
        (
            r#""" "a \"q\" \\" "x;y""#,
            vec![
                (T::Str, r#""""#),
                (T::Str, r#""a \"q\" \\""#),
                (T::Str, r#""x;y""#),
            ],
        ),
        // Strings may span lines, also right after a backslash.
        (
            "\"a\nb\\\nc\" d",
            vec![(T::Str, "\"a\nb\\\nc\""), (T::Atom, "d")],
        ),
    ]
}

/// Check a [`Lexer`].
///
/// # Panics
///
/// On the first input split wrongly.
pub fn check_lexer(lexer: &impl Lexer) {
    for (input, expected) in lexer_cases() {
        let mut got = Vec::new();
        let mut pos = 0;
        while let Some(Token { kind, start, end }) = lexer
            .next_token(input, pos)
            .unwrap_or_else(|e| panic!("lexing {input:?}: unexpected {e:?}"))
        {
            assert!(
                pos <= start && start < end,
                "lexing {input:?} from {pos}: token at {start}..{end} makes no progress"
            );
            got.push((kind, &input[start..end]));
            pos = end;
        }
        assert_eq!(got, expected, "lexing {input:?}");
    }
    for (input, start) in [("\"abc", 0), ("  \"", 2), (r#""a\""#, 0), (r#""a\"#, 0)] {
        assert_eq!(
            lexer.next_token(input, 0),
            Err(LexError { start }),
            "lexing the unterminated {input:?}"
        );
    }
    // Nothing after the token asked for is looked at.
    assert!(matches!(
        lexer.next_token("x \"unterminated", 0),
        Ok(Some(Token {
            start: 0,
            end: 1,
            ..
        }))
    ));
}

/// Check an [`IntFormat`].
///
/// # Panics
///
/// On the first integer formatted wrongly.
pub fn check_int_format(format: &impl IntFormat) {
    for i in [0, 7, -1, 10, -123, 1_000_000, i64::MAX, i64::MIN] {
        let mut out = String::from(">");
        format.write_int(i, &mut out);
        assert_eq!(out, format!(">{i}"));
    }
}

/// Check an [`Escape`].
///
/// # Panics
///
/// On the first string escaped wrongly.
pub fn check_escape(escape: &impl Escape) {
    for (raw, escaped) in [
        ("", ""),
        ("plain", "plain"),
        ("\"", "\\\""),
        ("\\", "\\\\"),
        ("\n", "\\n"),
        ("a\"b\\c\nd", "a\\\"b\\\\c\\nd"),
        ("\\n\"\"", "\\\\n\\\"\\\""),
        ("ä\n→😀\ttab", "ä\\n→😀\ttab"),
    ] {
        let mut out = String::from(">");
        escape.escape_into(raw, &mut out);
        assert_eq!(out, format!(">{escaped}"), "escaping {raw:?}");
    }
}

/// Check a [`Symbols`] table: equal text gives equal keys, a key is found by
/// the text it was made from, and clones share the table.
///
/// # Panics
///
/// On the first expectation it breaks.
pub fn check_symbols<S: Symbols>() {
    let table = S::default();
    let (a, b) = (table.key("a"), table.key("b"));
    assert!(a != b, "different symbols have equal keys");
    assert!(a == table.clone().key("a"), "a clone is a different table");
    assert!(
        a == table.key_shared(&Rc::from("a")),
        "shared text gives another key"
    );
    let matches = |key: &S::Key, symbol: &str| {
        table.query(symbol, |query| {
            std::borrow::Borrow::<S::Query>::borrow(key) == query
        })
    };
    assert_eq!(matches(&a, "a"), Some(true));
    assert_eq!(matches(&a, "b"), Some(false));
    // Never bound: either known to be, or equal to no key.
    assert_ne!(matches(&a, "never bound"), Some(true));
}

/// Check a [`ScopeMapPart`], from an empty scope to one larger than any
/// inline capacity.
///
/// # Panics
///
/// On the first expectation it breaks.
pub fn check_scope_map<M: ScopeMapPart>() {
    let mut map = M::Map::<String, usize, RandomState>::default();
    assert_eq!(map.get("a"), None);
    let name = |i: usize| format!("symbol-{i}");
    for i in 0..100 {
        map.insert(name(i), i);
    }
    // Rebinding replaces.
    map.insert(name(3), 300);
    for i in 0..100 {
        let expected = if i == 3 { 300 } else { i };
        assert_eq!(map.get(name(i).as_str()), Some(&expected));
    }
    assert_eq!(map.get("symbol-100"), None);
}

/// Check a [`StackGuard`]: it runs what it is given, exactly once, and
/// allows the nesting ordinary programs need.
///
/// # Panics
///
/// On the first expectation it breaks.
pub fn check_stack_guard<G: StackGuard>(guard: &G) {
    fn nest<G: StackGuard>(guard: &G, levels: usize) -> usize {
        if levels == 0 {
            return 0;
        }
        1 + guard.enter(
            || nest(guard, levels - 1),
            |e| panic!("ordinary nesting is refused: {e}"),
        )
    }
    assert_eq!(nest(guard, 500), 500);
}

/// Check a [`Clock`]: this century, and not running backwards.
///
/// # Panics
///
/// On the first expectation it breaks.
pub fn check_clock(clock: &impl Clock) {
    let first = clock.now_ms().expect("the clock works");
    // 2024-01-01 to 2100-01-01.
    assert!(
        (1_704_067_200_000..4_102_444_800_000).contains(&first),
        "{first} is not milliseconds since the Unix epoch"
    );
    std::thread::sleep(std::time::Duration::from_millis(5));
    assert!(clock.now_ms().expect("the clock works") > first);
}

/// Check a [`Files`] that is backed by the real file system.
///
/// # Panics
///
/// On the first expectation it breaks.
pub fn check_files(files: &impl Files) {
    let own = concat!(env!("CARGO_MANIFEST_DIR"), "/src/parts.rs");
    let text = files.read_to_string(own).expect("reads its own source");
    assert_eq!(text, include_str!("parts.rs"));
    assert!(files.read_to_string("/no/such/file").is_err());
}

/// Check a [`Segmenter`]: ASCII splits into characters, and nothing is lost.
///
/// # Panics
///
/// On the first expectation it breaks.
pub fn check_segmenter(segmenter: &impl Segmenter) {
    assert_eq!(segmenter.segments("abc"), ["a", "b", "c"]);
    for s in ["", "a b\n", "ä→😀", "e\u{301}", "👩‍👩‍👧"] {
        let segments = segmenter.segments(s);
        assert_eq!(segments.concat(), s);
        assert_eq!(segments.len(), segmenter.count(s), "counting {s:?}");
        assert!(segments.iter().all(|x| !x.is_empty()));
    }
}

/// Check a [`Diagnostics`]: the message survives, whatever the source looks
/// like and whether or not the error knows its position.
///
/// # Panics
///
/// On the first expectation it breaks.
pub fn check_diagnostics(diagnostics: &impl Diagnostics) {
    #[derive(Debug)]
    struct Failure(Option<usize>);
    impl fmt::Display for Failure {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("expected ')', got EOF")
        }
    }
    impl std::error::Error for Failure {}
    impl ReaderError for Failure {
        fn is_incomplete(&self) -> bool {
            true
        }
        fn offset(&self) -> Option<usize> {
            self.0
        }
    }

    for source in ["", "(1 2", "(a\n  \"ä→😀\"\n", "\n\n", "(ä\r\nb"] {
        let offsets = (0..=source.len()).filter(|&i| source.is_char_boundary(i));
        for offset in offsets.map(Some).chain([None]) {
            let text = diagnostics.render(source, &Failure(offset));
            assert!(
                text.contains("expected ')', got EOF"),
                "rendering an error at {offset:?} in {source:?} lost the message: {text:?}"
            );
            assert!(
                !text.ends_with('\n'),
                "rendering an error at {offset:?} in {source:?} ends in a newline"
            );
            assert!(!text.contains('\x1b'), "{text:?} contains escape codes");
        }
    }
}

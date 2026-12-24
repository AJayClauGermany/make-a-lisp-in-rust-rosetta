//! The `annotate-snippets` diagnostics: the renderer rustc and cargo use.

use annotate_snippets::{AnnotationKind, Level, Renderer, Snippet};
use mal_traits::parts::Diagnostics;
use mal_traits::{CrateRef, ReaderError, part_row};

/// Renders syntax errors with `annotate-snippets`, without colour.
#[derive(Debug, Clone, Copy, Default)]
pub struct AnnotateDiagnostics;

part_row! {
    AnnotateDiagnostics: Diagnostics, "annotate-snippets",
    &[CrateRef::new("annotate-snippets", "0.12.16", "https://github.com/rust-lang/annotate-snippets-rs")],
    "the rustc and cargo renderer; borrows everything it shows"
}

impl Diagnostics for AnnotateDiagnostics {
    fn render(&self, source: &str, error: &dyn ReaderError) -> String {
        let message = error.to_string();
        let Some(at) = error.position_in(source) else {
            return message;
        };
        let snippet = Snippet::source(source).annotation(AnnotationKind::Primary.span(at..at));
        let report = [Level::ERROR.primary_title(&message).element(snippet)];
        Renderer::plain().render(&report).trim_end().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_traits::Reader;

    #[test]
    fn conforms() {
        mal_testkit::check_diagnostics(&AnnotateDiagnostics);
    }

    #[test]
    fn shows_the_source_line() {
        let reader = mal_parts::PartsReader::<mal_parts::StdLexer>::default();
        let error = reader.read_str("(a\n ])").unwrap_err();
        let report = AnnotateDiagnostics.render("(a\n ])", &error);
        assert!(report.starts_with("error: unexpected ']'"), "{report}");
        assert!(report.contains("2 |  ])"), "{report}");
    }
}

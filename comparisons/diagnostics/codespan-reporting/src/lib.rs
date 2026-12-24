//! The `codespan-reporting` diagnostics: a rustc-style report.

use codespan_reporting::diagnostic::{Diagnostic, Label};
use codespan_reporting::files::SimpleFile;
use codespan_reporting::term;
use mal_traits::parts::Diagnostics;
use mal_traits::{CrateRef, ReaderError, part_row};

/// Renders syntax errors with `codespan-reporting`, without colour.
#[derive(Debug, Clone, Copy, Default)]
pub struct CodespanDiagnostics;

part_row! {
    CodespanDiagnostics: Diagnostics, "codespan-reporting",
    &[CrateRef::new("codespan-reporting", "0.13.1", "https://github.com/brendanzab/codespan")],
    "rustc-style report over a named file"
}

impl Diagnostics for CodespanDiagnostics {
    fn render(&self, source: &str, error: &dyn ReaderError) -> String {
        let message = error.to_string();
        let Some(at) = error.position_in(source) else {
            return message;
        };
        let file = SimpleFile::new("input", source);
        let diagnostic = Diagnostic::error()
            .with_message(&message)
            .with_label(Label::primary((), at..at));
        term::emit_into_string(&term::Config::default(), &file, &diagnostic)
            .map_or(message, |report| report.trim_end().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_traits::Reader;

    #[test]
    fn conforms() {
        mal_testkit::check_diagnostics(&CodespanDiagnostics);
    }

    #[test]
    fn shows_the_source_line() {
        let reader = mal_parts::PartsReader::<mal_parts::StdLexer>::default();
        let error = reader.read_str("(a\n ])").unwrap_err();
        let report = CodespanDiagnostics.render("(a\n ])", &error);
        assert!(report.starts_with("error: unexpected ']'"), "{report}");
        assert!(report.contains("input:2:2"), "{report}");
    }
}

//! The `ariadne` diagnostics: a framed report with a label under the error.

use ariadne::{Config, IndexType, Label, Report, ReportKind, Source};
use mal_traits::parts::Diagnostics;
use mal_traits::{CrateRef, ReaderError, part_row};

/// Renders syntax errors with `ariadne`, without colour.
#[derive(Debug, Clone, Copy, Default)]
pub struct AriadneDiagnostics;

part_row! {
    AriadneDiagnostics: Diagnostics, "ariadne",
    &[CrateRef::new("ariadne", "0.6.0", "https://github.com/zesterer/ariadne")],
    "framed report with a label under the position; can take byte offsets"
}

impl Diagnostics for AriadneDiagnostics {
    fn render(&self, source: &str, error: &dyn ReaderError) -> String {
        let message = error.to_string();
        let Some(at) = error.position_in(source) else {
            return message;
        };
        let mut out = Vec::new();
        // A custom report kind would name this a syntax error, but is printed
        // in its own colour even `with_color(false)`.
        let written = Report::build(ReportKind::Error, at..at)
            .with_config(
                Config::default()
                    .with_color(false)
                    .with_index_type(IndexType::Byte),
            )
            .with_message(&message)
            .with_label(Label::new(at..at).with_message("here"))
            .finish()
            .write(Source::from(source), &mut out);
        match (written, String::from_utf8(out)) {
            (Ok(()), Ok(report)) => report.trim_end().to_owned(),
            _ => message,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mal_traits::Reader;

    #[test]
    fn conforms() {
        mal_testkit::check_diagnostics(&AriadneDiagnostics);
    }

    #[test]
    fn shows_the_source_line() {
        let reader = mal_parts::PartsReader::<mal_parts::StdLexer>::default();
        let error = reader.read_str("(a\n ])").unwrap_err();
        let report = AriadneDiagnostics.render("(a\n ])", &error);
        assert!(report.starts_with("Error: unexpected ']'"), "{report}");
        assert!(report.contains("2 │  ])"), "{report}");
    }
}

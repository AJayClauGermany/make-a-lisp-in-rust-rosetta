//! The `unicode-segmentation` segmenter: extended grapheme clusters, so an
//! accented letter or an emoji family counts as one character.

use mal_traits::parts::Segmenter;
use mal_traits::{CrateRef, part_row};
use unicode_segmentation::UnicodeSegmentation;

/// Splits strings into extended grapheme clusters.
#[derive(Debug, Clone, Copy, Default)]
pub struct GraphemeSegmenter;

part_row! {
    GraphemeSegmenter: Segmenter, "unicode-segmentation",
    &[CrateRef::new("unicode-segmentation", "1.13.3", "https://github.com/unicode-rs/unicode-segmentation")],
    "extended grapheme clusters (UAX #29)"
}

impl Segmenter for GraphemeSegmenter {
    fn segments<'a>(&self, s: &'a str) -> Vec<&'a str> {
        s.graphemes(true).collect()
    }

    fn count(&self, s: &str) -> usize {
        s.graphemes(true).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conforms() {
        mal_testkit::check_segmenter(&GraphemeSegmenter);
    }

    #[test]
    fn clusters_count_once() {
        assert_eq!(GraphemeSegmenter.segments("e\u{301}x"), ["e\u{301}", "x"]);
        assert_eq!(GraphemeSegmenter.count("👩‍👩‍👧"), 1);
    }
}

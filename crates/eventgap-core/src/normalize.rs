//! Checked text normalization for clustering (REQ-EVG-003).
//!
//! Pure, total, allocation-capped: normalization never panics on
//! arbitrary input and never allocates unboundedly (fuzz target:
//! `normalize_fuzz`).

use std::collections::BTreeSet;
use std::string::String;
use std::vec::Vec;

/// Hard upper bound on normalized output length (REQ-101).
pub const MAX_NORMALIZED_LEN: usize = 512;

/// Normalize a title for clustering: lowercase, keep ASCII
/// alphanumeric + whitespace, collapse runs of whitespace, cap at
/// [`MAX_NORMALIZED_LEN`]. Non-ASCII letters are folded to `_` so the
/// token stream stays stable across sources.
#[must_use]
pub fn normalize_title(input: &str) -> String {
    let mut out = String::with_capacity(input.len().min(MAX_NORMALIZED_LEN));
    let mut last_was_space = true; // leading spaces collapse away
    for ch in input.chars() {
        let mapped: Option<char> = if ch.is_ascii_alphanumeric() {
            Some(ch.to_ascii_lowercase())
        } else if ch.is_whitespace() {
            Some(' ')
        } else {
            Some('_')
        };
        let mapped = mapped.unwrap_or(' ');
        if mapped == ' ' && last_was_space {
            continue;
        }
        last_was_space = mapped == ' ';
        if out.len() < MAX_NORMALIZED_LEN {
            out.push(mapped);
        }
    }
    out.trim_end().to_owned()
}

/// Tokenize a normalized title (split on whitespace).
#[must_use]
pub fn tokens(normalized: &str) -> Vec<&str> {
    normalized.split(' ').filter(|t| !t.is_empty()).collect()
}

/// Jaccard similarity of two normalized titles' token sets, `0.0..=1.0`.
#[must_use]
pub fn jaccard(a: &str, b: &str) -> f64 {
    let set_a: BTreeSet<&str> = tokens(a).into_iter().collect();
    let set_b: BTreeSet<&str> = tokens(b).into_iter().collect();
    if set_a.is_empty() && set_b.is_empty() {
        return 0.0;
    }
    let inter = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();
    f64::from(u32::try_from(inter).unwrap_or(0))
        / f64::from(u32::try_from(union).unwrap_or(1).max(1))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{jaccard, normalize_title};

    #[test]
    fn normalizes_and_caps() {
        assert_eq!(
            normalize_title("  Flood   disrupts\r\nPower Grid! "),
            "flood disrupts power grid_"
        );
        let long = "a".repeat(4_000);
        assert_eq!(normalize_title(&long).len(), super::MAX_NORMALIZED_LEN);
    }

    #[test]
    fn jaccard_bounds() {
        assert!(jaccard("flood hits wales", "flood hits wales") > 0.99);
        assert!(jaccard("flood hits wales", "strike closes port") < 0.2);
        assert_eq!(jaccard("", ""), 0.0);
    }
}

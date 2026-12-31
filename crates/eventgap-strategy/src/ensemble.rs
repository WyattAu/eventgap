//! Ensemble hypothesis generation (WORK-PROGRAM #88): two
//! independent models propose; only *convergent* statements survive.
//! Convergence = token-Jaccard ≥ [`AGREEMENT_THRESHOLD`] over the
//! normalized statements. Cuts confabulation without trusting either
//! model alone.

use eventgap_analyze::hypothesize::HypothesisDraft;
use eventgap_core::normalize::{jaccard, normalize_title};

/// Statement agreement threshold (normalized token Jaccard).
pub const AGREEMENT_THRESHOLD: f64 = 0.6;

/// Keep drafts from `b` that agree with some draft in `a`.
#[must_use]
pub fn agree(a: &[HypothesisDraft], b: &[HypothesisDraft]) -> Vec<HypothesisDraft> {
    let normalized: Vec<String> = a
        .iter()
        .map(|draft| normalize_title(&draft.statement))
        .collect();
    b.iter()
        .filter(|draft_b| {
            let statement_b = normalize_title(&draft_b.statement);
            normalized
                .iter()
                .any(|statement_a| jaccard(statement_a, &statement_b) >= AGREEMENT_THRESHOLD)
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{agree, HypothesisDraft};

    fn draft(statement: &str) -> HypothesisDraft {
        HypothesisDraft {
            statement: statement.to_owned(),
            mechanism: "m".to_owned(),
            affected: Vec::new(),
            sic_codes: Vec::new(),
            geography: "uk".to_owned(),
            confidence: 0.9,
        }
    }

    #[test]
    fn only_convergent_survive() {
        let a = vec![draft("generator hire demand unserved after flooding")];
        let b = vec![
            draft("generator hire demand unserved after the flooding"),
            draft("nft market for flood insurance"),
        ];
        let agreed = agree(&a, &b);
        assert_eq!(agreed.len(), 1);
        assert!(agreed.first().expect("one").statement.contains("generator"));
    }

    #[test]
    fn empty_side_agrees_on_nothing() {
        let a = vec![draft("x")];
        assert!(agree(&a, &[]).is_empty());
        assert!(agree(&[], &a).is_empty());
    }
}

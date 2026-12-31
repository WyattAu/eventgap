//! The evidence gate (REQ-EVG-004): a hypothesis leaves `draft` only
//! with ≥2 *distinct* evidence kinds and adequate confidence. Two
//! news articles about one event are one kind — independent
//! artifacts only.

use eventgap_core::model::{Hypothesis, HypothesisStatus};

/// Confidence below this rejects outright (confabulation guard).
pub const MIN_CONFIDENCE: f64 = 0.4;

/// Distinct evidence kinds required to verify.
pub const REQUIRED_KINDS: usize = 2;

/// Apply the gate in place: sets `status` from evidence kinds +
/// confidence. Verified/Draft/Rejected only — expiry and outcomes
/// are set elsewhere.
pub fn gate(hypothesis: &mut Hypothesis) {
    hypothesis.status = if hypothesis.confidence < MIN_CONFIDENCE {
        HypothesisStatus::Rejected
    } else if hypothesis.evidence_kinds.len() >= REQUIRED_KINDS {
        HypothesisStatus::Verified
    } else {
        HypothesisStatus::Draft
    };
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{gate, REQUIRED_KINDS};
    use eventgap_core::model::{EvidenceKind, EvidenceRef, Hypothesis, HypothesisStatus};

    fn hypothesis(kinds: &[EvidenceKind], confidence: f64) -> Hypothesis {
        let evidence: Vec<EvidenceRef> = kinds
            .iter()
            .enumerate()
            .map(|(idx, kind)| EvidenceRef {
                kind: *kind,
                reference: format!("ref-{idx}"),
                note: "test".to_owned(),
            })
            .collect();
        Hypothesis {
            id: eventgap_core::model::HypothesisId::new(eventgap_core::model::id_from_hash(
                eventgap_core::model::fnv1a(b"g"),
            )),
            event_id: eventgap_core::model::EventId::new(eventgap_core::model::id_from_hash(
                eventgap_core::model::fnv1a(b"e"),
            )),
            statement: "s".to_owned(),
            mechanism: "m".to_owned(),
            affected: Vec::new(),
            sic_codes: Vec::new(),
            geography: "uk".to_owned(),
            evidence_kinds: kinds.iter().copied().collect(),
            evidence,
            confidence,
            status: HypothesisStatus::Draft,
            created_day: 20_000,
            expires_day: 20_021,
            provenance_hash: 0,
            prompt_hash: 0,
        }
    }

    #[test]
    fn two_distinct_kinds_verify() {
        let mut subject = hypothesis(&[EvidenceKind::News, EvidenceKind::Formation], 0.8);
        gate(&mut subject);
        assert_eq!(subject.status, HypothesisStatus::Verified);
    }

    #[test]
    fn same_kind_twice_stays_draft() {
        let mut subject = hypothesis(&[EvidenceKind::News, EvidenceKind::News], 0.8);
        gate(&mut subject);
        assert_eq!(subject.status, HypothesisStatus::Draft);
    }

    #[test]
    fn low_confidence_rejects_even_with_evidence() {
        let mut subject = hypothesis(&[EvidenceKind::News, EvidenceKind::Tender], 0.2);
        gate(&mut subject);
        assert_eq!(subject.status, HypothesisStatus::Rejected);
    }

    #[test]
    fn adversarial_single_kind_news_cannot_verify() {
        // WORK-PROGRAM #105: even "authoritative" single-kind news
        // (claiming a ban/policy shift) must not verify alone.
        let mut subject = hypothesis(&[EvidenceKind::News], 0.95);
        gate(&mut subject);
        assert_eq!(subject.status, HypothesisStatus::Draft);
    }

    #[test]
    fn required_kinds_is_two() {
        assert_eq!(REQUIRED_KINDS, 2);
    }
}

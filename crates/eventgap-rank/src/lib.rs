//! Explainable ranking (REQ-EVG-008, opphub-rank style): every
//! factor and its contribution is recorded in the output, so a score
//! is always auditable. Factors:
//!
//! * **novelty** — small clusters and unseen SIC codes score higher
//!   (a crowd is not an edge).
//! * **evidence** — distinct evidence kinds, saturating at three.
//! * **addressability** — per-lane priors (hard artifacts like
//!   filings/tenders are more actionable than news).
//! * **freshness** — linear decay from created day to expiry.

use std::collections::{BTreeMap, BTreeSet};

use eventgap_core::model::{EvidenceKind, Hypothesis, HypothesisStatus, Scored, SourceKind};

/// Errors from the ranker.
#[derive(Debug, thiserror::Error)]
pub enum RankError {
    /// The profile file is malformed or weights do not sum to 1.
    #[error("rank profile: {0}")]
    Profile(String),
}

/// Factor weights (must sum to 1.0 within tolerance).
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Weights {
    /// Weight for the novelty factor.
    pub novelty: f64,
    /// Weight for the evidence factor.
    pub evidence: f64,
    /// Weight for the addressability factor.
    pub addressability: f64,
    /// Weight for the freshness factor.
    pub freshness: f64,
}

/// A ranking profile (`profile.toml`): weights + expiry policy.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct RankProfile {
    /// Factor weights.
    pub weights: Weights,
    /// Hypothesis lifetime used at analyze time (informational here;
    /// the analyze stage owns expiry).
    #[serde(default = "default_expiry")]
    pub expiry_days: i64,
    /// Minimum total to include in a digest.
    #[serde(default = "default_min_total")]
    pub min_total: f64,
}

fn default_expiry() -> i64 {
    21
}

fn default_min_total() -> f64 {
    0.3
}

impl RankProfile {
    /// Parse a `profile.toml` document, validating weights.
    ///
    /// # Errors
    ///
    /// [`RankError::Profile`] on malformed TOML or invalid weights.
    pub fn parse_profile(text: &str) -> Result<RankProfile, RankError> {
        let profile: RankProfile =
            toml::from_str(text).map_err(|source| RankError::Profile(format!("toml: {source}")))?;
        profile.weights.validate()?;
        Ok(profile)
    }
}

impl Weights {
    /// Validate: all weights finite, within `0.0..=1.0`, summing to
    /// 1.0 ± 1e-6.
    ///
    /// # Errors
    ///
    /// [`RankError::Profile`] with the specific violation.
    pub fn validate(&self) -> Result<(), RankError> {
        for (name, value) in [
            ("novelty", self.novelty),
            ("evidence", self.evidence),
            ("addressability", self.addressability),
            ("freshness", self.freshness),
        ] {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(RankError::Profile(format!("{name}={value} out of range")));
            }
        }
        let sum = self.novelty + self.evidence + self.addressability + self.freshness;
        if (sum - 1.0).abs() > 1e-6 {
            return Err(RankError::Profile(format!("weights sum to {sum}, not 1.0")));
        }
        Ok(())
    }
}

/// Per-lane addressability priors (editable at runtime by config in
/// a later revision; these defaults encode "hard artifacts beat
/// news").
#[must_use]
pub fn lane_addressability(source: SourceKind) -> f64 {
    match source {
        SourceKind::Gdelt | SourceKind::Rss => 0.5,
        SourceKind::CompaniesHouse | SourceKind::Tenders => 0.9,
        SourceKind::Complaints => 0.7,
    }
}

/// Context the scorer needs beyond the hypothesis itself.
#[derive(Debug, Clone, Default)]
pub struct ScoreContext {
    /// Event size (cluster member count): bigger cluster → less novel.
    pub event_size: usize,
    /// Count of existing hypotheses per SIC code (unseen SIC → bonus).
    pub sic_counts: BTreeMap<String, usize>,
    /// Today (days since epoch) — freshness anchor.
    pub today: i64,
}

/// Score one hypothesis. Total is the weighted sum; every factor and
/// contribution lands in `explanation` (ordered, one line each).
#[must_use]
pub fn score(hypothesis: &Hypothesis, context: &ScoreContext, weights: &Weights) -> Scored {
    let lifetime = (hypothesis.expires_day - hypothesis.created_day).max(1);
    let age = (context.today - hypothesis.created_day).clamp(0, lifetime);
    let freshness = 1.0
        - (f64::from(i32::try_from(age).unwrap_or(i32::MAX))
            / f64::from(i32::try_from(lifetime).unwrap_or(i32::MAX)));

    let unseen = hypothesis
        .sic_codes
        .iter()
        .any(|sic| context.sic_counts.get(sic).copied().unwrap_or(0) == 0);
    let size_factor =
        1.0 / (1.0 + 0.5 * f64::from(u32::try_from(context.event_size).unwrap_or(u32::MAX)));
    let novelty = (size_factor * if unseen { 1.2 } else { 1.0 }).min(1.0);

    let evidence = (f64::from(u32::try_from(hypothesis.evidence_kinds.len()).unwrap_or(u32::MAX))
        / 3.0)
        .min(1.0);

    let mut lanes: BTreeSet<SourceKind> = BTreeSet::new();
    for kind in &hypothesis.evidence_kinds {
        let lane = match kind {
            EvidenceKind::News => SourceKind::Gdelt,
            EvidenceKind::Complaint => SourceKind::Complaints,
            EvidenceKind::Formation => SourceKind::CompaniesHouse,
            EvidenceKind::Tender => SourceKind::Tenders,
        };
        lanes.insert(lane);
    }
    let addressability = if lanes.is_empty() {
        0.3
    } else {
        lanes
            .iter()
            .map(|lane| lane_addressability(*lane))
            .sum::<f64>()
            / f64::from(u32::try_from(lanes.len()).unwrap_or(1))
    };

    let total = weights.novelty * novelty
        + weights.evidence * evidence
        + weights.addressability * addressability
        + weights.freshness * freshness;

    Scored {
        hypothesis_id: hypothesis.id,
        novelty,
        evidence,
        addressability,
        freshness,
        total,
        explanation: vec![
            format!(
                "novelty={novelty:.2} (cluster size {}, {})",
                context.event_size,
                if unseen {
                    "unseen SIC bonus"
                } else {
                    "SIC already tracked"
                }
            ),
            format!(
                "evidence={evidence:.2} ({} distinct kinds)",
                hypothesis.evidence_kinds.len()
            ),
            format!("addressability={addressability:.2} ({} lanes)", lanes.len()),
            format!(
                "freshness={freshness:.2} (day {} of {} lifetime)",
                age, lifetime
            ),
        ],
    }
}

/// Rank hypotheses: verified (and optionally drafts) first by total,
/// then id key for stable ties. Expired/rejected/hit/miss never rank.
#[must_use]
pub fn rank(
    hypotheses: &[Hypothesis],
    context_for: impl Fn(&Hypothesis) -> ScoreContext,
    weights: &Weights,
    include_drafts: bool,
) -> Vec<Scored> {
    let mut scored: Vec<(Scored, String)> = hypotheses
        .iter()
        .filter(|hypothesis| match hypothesis.status {
            HypothesisStatus::Verified => true,
            HypothesisStatus::Draft => include_drafts,
            _ => false,
        })
        .map(|hypothesis| {
            let scored = score(hypothesis, &context_for(hypothesis), weights);
            let key = eventgap_core::model::key_for(eventgap_core::model::fnv1a(
                scored.hypothesis_id.to_string().as_bytes(),
            ));
            (scored, key)
        })
        .collect();
    // Stable, explainable order: total desc, then key asc.
    scored.sort_by(|a, b| {
        b.0.total
            .partial_cmp(&a.0.total)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.1.cmp(&b.1))
    });
    scored.into_iter().map(|(scored, _)| scored).collect()
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{lane_addressability, rank, score, RankProfile, ScoreContext, Weights};
    use eventgap_core::model::{
        fnv1a, id_from_hash, EventId, EvidenceKind, EvidenceRef, Hypothesis, HypothesisId,
        HypothesisStatus, SourceKind,
    };
    use std::collections::{BTreeMap, BTreeSet};

    fn weights() -> Weights {
        Weights {
            novelty: 0.3,
            evidence: 0.3,
            addressability: 0.2,
            freshness: 0.2,
        }
    }

    fn hypothesis(kinds: &[EvidenceKind]) -> Hypothesis {
        Hypothesis {
            id: HypothesisId::new(id_from_hash(fnv1a(b"r1"))),
            event_id: EventId::new(id_from_hash(fnv1a(b"e1"))),
            statement: "s".to_owned(),
            mechanism: "m".to_owned(),
            affected: Vec::new(),
            sic_codes: vec!["62012".to_owned()],
            geography: "uk".to_owned(),
            evidence: Vec::new(),
            evidence_kinds: kinds.iter().copied().collect(),
            confidence: 0.9,
            status: HypothesisStatus::Verified,
            created_day: 20_000,
            expires_day: 20_021,
            provenance_hash: 0,
            prompt_hash: 0,
        }
    }

    #[test]
    fn weights_validate() {
        assert!(weights().validate().is_ok());
        let bad = Weights {
            novelty: 0.5,
            ..weights()
        };
        assert!(bad.validate().is_err());
    }

    #[test]
    fn profile_parses() {
        // min_total lives at the top level; only weights are nested.
        let text = "min_total = 0.5\n\n[weights]\nnovelty = 0.4\nevidence = 0.3\naddressability = 0.2\nfreshness = 0.1\n";
        let profile = RankProfile::parse_profile(text).expect("profile");
        assert_eq!(profile.min_total, 0.5);
    }

    #[test]
    fn scoring_is_explainable_and_decaying() {
        let fresh = hypothesis(&[EvidenceKind::News, EvidenceKind::Formation]);
        let ctx = ScoreContext {
            event_size: 1,
            sic_counts: BTreeMap::new(),
            today: 20_000,
        };
        let scored = score(&fresh, &ctx, &weights());
        assert!((0.0..=1.0).contains(&scored.total));
        assert_eq!(scored.explanation.len(), 4);
        // Same hypothesis at expiry edge is less fresh.
        let stale_ctx = ScoreContext {
            today: 20_021,
            ..ctx
        };
        let stale = score(&fresh, &stale_ctx, &weights());
        assert!(stale.freshness < scored.freshness);
    }

    #[test]
    fn lane_priors_rank_hard_artifacts_higher() {
        assert!(
            lane_addressability(SourceKind::CompaniesHouse)
                > lane_addressability(SourceKind::Gdelt)
        );
    }

    #[test]
    fn rank_filters_and_orders() {
        let verified = hypothesis(&[EvidenceKind::News, EvidenceKind::Formation]);
        let mut draft = hypothesis(&[EvidenceKind::News]);
        draft.status = HypothesisStatus::Draft;
        let mut rejected = hypothesis(&[EvidenceKind::News]);
        rejected.status = HypothesisStatus::Rejected;
        let all = vec![verified, draft, rejected];
        let ranked = rank(&all, |_| ScoreContext::default(), &weights(), false);
        assert_eq!(ranked.len(), 1);
        let with_drafts = rank(&all, |_| ScoreContext::default(), &weights(), true);
        assert_eq!(with_drafts.len(), 2);
    }
}

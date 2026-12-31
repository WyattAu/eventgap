//! Thesis-level portfolio (WORK-PROGRAM #92) + paper trading
//! (WORK-PROGRAM #93). Opportunities are grouped into theses; theses
//! — not individual opportunities — are what get evaluated. Real
//! deployment is gated behind a measured paper hit-rate.

use serde::{Deserialize, Serialize};

/// A thesis: a group of hypothesis store keys sharing one bet about
/// the world (e.g. "flood-driven equipment hire gaps").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thesis {
    /// Stable thesis id.
    pub id: String,
    /// One-sentence claim.
    pub statement: String,
    /// Member hypothesis keys.
    pub members: Vec<String>,
}

/// Rollup per thesis (hit-rate over outcomes of member hypotheses).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThesisStats {
    /// Thesis id.
    pub id: String,
    /// Members recorded.
    pub members: usize,
    /// Members with a recorded outcome.
    pub scored: usize,
    /// Recorded hits.
    pub hits: usize,
    /// Recorded misses.
    pub misses: usize,
    /// Hit-rate among scored (`None` when nothing scored yet).
    pub hit_rate: Option<f64>,
}

/// Rollup theses: outcomes looked up by hypothesis key.
#[must_use]
pub fn rollup(
    theses: &[Thesis],
    outcomes: &std::collections::BTreeMap<String, eventgap_core::model::Outcome>,
) -> Vec<ThesisStats> {
    theses
        .iter()
        .map(|thesis| {
            let mut scored = 0usize;
            let mut hits = 0usize;
            let mut misses = 0usize;
            for member in &thesis.members {
                if let Some(outcome) = outcomes.get(member) {
                    scored += 1;
                    match outcome.verdict {
                        eventgap_core::model::Verdict::Hit => hits += 1,
                        eventgap_core::model::Verdict::Miss => misses += 1,
                    }
                }
            }
            let total = hits + misses;
            ThesisStats {
                id: thesis.id.clone(),
                members: thesis.members.len(),
                scored,
                hits,
                misses,
                hit_rate: if total == 0 {
                    None
                } else {
                    Some(
                        f64::from(u32::try_from(hits).unwrap_or(u32::MAX))
                            / f64::from(u32::try_from(total).unwrap_or(1)),
                    )
                },
            }
        })
        .collect()
}

/// Deployment policy (WORK-PROGRAM #93): paper-trade until the
/// thesis shows a measured hit-rate on a minimum sample.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct DeploymentPolicy {
    /// Minimum scored outcomes before real deployment.
    #[serde(default = "default_min_sample")]
    pub min_sample: usize,
    /// Minimum hit-rate (0.0..=1.0) to deploy.
    #[serde(default = "default_min_rate")]
    pub min_hit_rate: f64,
}

fn default_min_sample() -> usize {
    5
}

fn default_min_rate() -> f64 {
    0.5
}

impl Default for DeploymentPolicy {
    fn default() -> Self {
        Self {
            min_sample: default_min_sample(),
            min_hit_rate: default_min_rate(),
        }
    }
}

/// Deployment decision for one thesis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Record would-be actions only (no capital, no commitments).
    Paper,
    /// Hit-rate earned: real deployment allowed.
    Deploy,
}

/// The stage a thesis is in, given the policy.
#[must_use]
pub fn stage(stats: &ThesisStats, policy: &DeploymentPolicy) -> Stage {
    match stats.hit_rate {
        Some(rate) if stats.scored >= policy.min_sample && rate >= policy.min_hit_rate => {
            Stage::Deploy
        }
        _ => Stage::Paper,
    }
}

/// One paper trade: the would-be action, recorded for the eval
/// corpus (WORK-PROGRAM #93 — nothing has validated a real bet yet,
/// and the ledger says so).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaperTrade {
    /// Trade id (hash of hypothesis key + opened day).
    pub id: String,
    /// The hypothesis this trade would act on.
    pub hypothesis_key: String,
    /// What would be done (e.g. "launch generator-hire landing page").
    pub action: String,
    /// Day the paper position opened.
    pub opened_day: i64,
    /// Day it was resolved (outcome recorded), when resolved.
    pub closed_day: Option<i64>,
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{rollup, stage, DeploymentPolicy, PaperTrade, Stage, Thesis};
    use eventgap_core::model::{fnv1a, Outcome, Verdict};
    use std::collections::BTreeMap;

    #[test]
    fn rollup_rates() {
        let thesis = Thesis {
            id: "t1".to_owned(),
            statement: "flood hire".to_owned(),
            members: vec!["k1".to_owned(), "k2".to_owned(), "k3".to_owned()],
        };
        let mut outcomes = BTreeMap::new();
        outcomes.insert(
            "k1".to_owned(),
            Outcome {
                hypothesis_id: eventgap_core::model::HypothesisId::new(
                    eventgap_core::model::id_from_hash(fnv1a(b"1")),
                ),
                verdict: Verdict::Hit,
                reviewed_day: 1,
                notes: String::new(),
            },
        );
        outcomes.insert(
            "k2".to_owned(),
            Outcome {
                hypothesis_id: eventgap_core::model::HypothesisId::new(
                    eventgap_core::model::id_from_hash(fnv1a(b"2")),
                ),
                verdict: Verdict::Miss,
                reviewed_day: 1,
                notes: String::new(),
            },
        );
        let stats = rollup(std::slice::from_ref(&thesis), &outcomes);
        let first = stats.first().expect("stats");
        assert_eq!(first.scored, 2);
        assert_eq!(first.hits, 1);
        assert_eq!(first.hit_rate, Some(0.5));
    }

    #[test]
    fn stage_gates_deployment() {
        let policy = DeploymentPolicy::default();
        let mut stats = super::ThesisStats {
            id: "t".to_owned(),
            members: 5,
            scored: 3,
            hits: 3,
            misses: 0,
            hit_rate: Some(1.0),
        };
        assert_eq!(stage(&stats, &policy), Stage::Paper); // sample too small
        stats.scored = 5;
        assert_eq!(stage(&stats, &policy), Stage::Deploy);
        stats.hit_rate = Some(0.4);
        assert_eq!(stage(&stats, &policy), Stage::Paper);
    }

    #[test]
    fn paper_trade_serializes() {
        let trade = PaperTrade {
            id: "pt1".to_owned(),
            hypothesis_key: "k".to_owned(),
            action: "landing page".to_owned(),
            opened_day: 20_000,
            closed_day: None,
        };
        let json = serde_json::to_string(&trade).expect("serializes");
        assert!(json.contains("\"stage\"") || json.contains("landing page"));
    }
}

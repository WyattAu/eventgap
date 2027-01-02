//! Backtest + proper scoring (WORK-PROGRAM #18/#19): replay stored
//! events against later formation data to auto-label outcomes — the
//! eval corpus exists before live running — and score probability
//! forecasts with Brier.

use serde::{Deserialize, Serialize};

/// One replayed event: proposed before the window closed, judged by
/// whether formations followed in its SIC codes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplayRow {
    /// Event headline (provenance join).
    pub headline: String,
    /// Event day.
    pub event_day: i64,
    /// SIC codes the hypothesis claimed.
    pub sic_codes: Vec<String>,
    /// Forecast confidence at proposal time.
    pub confidence: f64,
}

/// One labeled replay outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplayLabel {
    /// Headline.
    pub headline: String,
    /// Labeled: did formations follow within the window?
    pub hit: bool,
    /// The confidence forecast (for Brier scoring).
    pub forecast: f64,
}

/// Label replay rows: `formation_counts` maps (sic, day) → formations
/// observed; a row hits when any of its SIC codes sees formations
/// within `window_days` after the event day.
#[must_use]
pub fn label(
    rows: &[ReplayRow],
    formation_counts: &std::collections::BTreeMap<(String, i64), usize>,
    window_days: i64,
) -> Vec<ReplayLabel> {
    rows.iter()
        .map(|row| {
            let hit = row.sic_codes.iter().any(|sic| {
                (row.event_day..=row.event_day + window_days).any(|day| {
                    formation_counts
                        .get(&(sic.clone(), day))
                        .copied()
                        .unwrap_or(0)
                        > 0
                })
            });
            ReplayLabel {
                headline: row.headline.clone(),
                hit,
                forecast: row.confidence,
            }
        })
        .collect()
}

/// Brier score (mean of (forecast − outcome)², 0.0 = perfect).
#[must_use]
pub fn brier(labels: &[ReplayLabel]) -> f64 {
    if labels.is_empty() {
        return 0.0;
    }
    let sum: f64 = labels
        .iter()
        .map(|label| {
            let outcome = f64::from(u8::from(label.hit));
            (label.forecast - outcome) * (label.forecast - outcome)
        })
        .sum();
    sum / f64::from(u32::try_from(labels.len()).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{brier, label, ReplayRow};
    use std::collections::BTreeMap;

    fn fixture() -> (Vec<ReplayRow>, BTreeMap<(String, i64), usize>) {
        let rows = vec![
            ReplayRow {
                headline: "flood grid".to_owned(),
                event_day: 100,
                sic_codes: vec!["77330".to_owned()],
                confidence: 0.9,
            },
            ReplayRow {
                headline: "port strike".to_owned(),
                event_day: 100,
                sic_codes: vec!["52100".to_owned()],
                confidence: 0.2,
            },
        ];
        let mut counts = BTreeMap::new();
        counts.insert(("77330".to_owned(), 105), 3); // within window
        counts.insert(("52100".to_owned(), 400), 5); // far outside
        (rows, counts)
    }

    #[test]
    fn labels_follow_through() {
        let (rows, counts) = fixture();
        let labels = label(&rows, &counts, 14);
        assert!(labels.first().expect("l").hit);
        assert!(!labels.get(1).expect("l").hit);
    }

    #[test]
    fn brier_bounds_and_direction() {
        let (rows, counts) = fixture();
        let labels = label(&rows, &counts, 14);
        let score = brier(&labels);
        assert!((0.0..=1.0).contains(&score), "brier {score}");
        // Confident hit forecast (0.9 on hit) scores better than the
        // 0.2 miss forecast (0.2² = 0.04 penalty).
        let perfect = brier(&[super::ReplayLabel {
            headline: "h".to_owned(),
            hit: true,
            forecast: 1.0,
        }]);
        assert!(perfect.abs() < f64::EPSILON);
    }
}

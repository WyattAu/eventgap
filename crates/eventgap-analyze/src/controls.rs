//! Difference-in-differences controls (WORK-PROGRAM #82): does the
//! affected sector actually move post-event beyond the matched
//! control's movement? Arithmetic over means — deliberately no
//! statistics dependency; significance is a human review question,
//! the module outputs the estimate and the inputs that produced it.

use serde::{Deserialize, Serialize};

/// Pre/post series for one group (treated = affected SIC, control =
/// matched unaffected SIC). Counts are formation counts per window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupSeries {
    /// Formation counts before the event, one per window.
    pub pre: Vec<f64>,
    /// Formation counts after the event, one per window.
    pub post: Vec<f64>,
}

impl GroupSeries {
    /// Mean of a slice; `None` on empty (caller decides).
    #[must_use]
    pub fn mean(values: &[f64]) -> Option<f64> {
        if values.is_empty() {
            return None;
        }
        let n = f64::from(u32::try_from(values.len()).unwrap_or(u32::MAX));
        Some(values.iter().sum::<f64>() / n)
    }

    /// `DiD` estimate: (treated post − treated pre) − (control post −
    /// control pre). Positive ⇒ the affected sector moved beyond the
    /// control's background movement.
    #[must_use]
    pub fn estimate(treated: &GroupSeries, control: &GroupSeries) -> Option<DiDResult> {
        let treated_pre = GroupSeries::mean(&treated.pre)?;
        let treated_post = GroupSeries::mean(&treated.post)?;
        let control_pre = GroupSeries::mean(&control.pre)?;
        let control_post = GroupSeries::mean(&control.post)?;
        Some(DiDResult {
            estimate: (treated_post - treated_pre) - (control_post - control_pre),
            treated_pre,
            treated_post,
            control_pre,
            control_post,
            windows_pre: treated.pre.len(),
            windows_post: treated.post.len(),
        })
    }
}

/// The `DiD` result plus the inputs (explainable, REQ-EVG-008 spirit).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiDResult {
    /// The estimate (formations per window).
    pub estimate: f64,
    /// Treated pre-mean.
    pub treated_pre: f64,
    /// Treated post-mean.
    pub treated_post: f64,
    /// Control pre-mean.
    pub control_pre: f64,
    /// Control post-mean.
    pub control_post: f64,
    /// Treated pre window count.
    pub windows_pre: usize,
    /// Treated post window count.
    pub windows_post: usize,
}

impl DiDResult {
    /// One-line explanation for the hypothesis evidence note.
    #[must_use]
    pub fn explain(&self) -> String {
        format!(
            "DiD estimate {:+.2} formations/window (treated {}→{}, control {}→{}, {}→{} windows)",
            self.estimate,
            self.treated_pre,
            self.treated_post,
            self.control_pre,
            self.control_post,
            self.windows_pre,
            self.windows_post
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::GroupSeries;

    #[test]
    fn detects_treatment_above_control() {
        let treated = GroupSeries {
            pre: vec![2.0, 2.0],
            post: vec![8.0, 8.0],
        };
        let control = GroupSeries {
            pre: vec![3.0, 3.0],
            post: vec![4.0, 4.0],
        };
        let result = GroupSeries::estimate(&treated, &control).expect("estimate");
        assert!(
            (result.estimate - 5.0).abs() < f64::EPSILON,
            "{}",
            result.estimate
        );
        assert!(result.explain().contains("+5.00"));
    }

    #[test]
    fn background_movement_cancels() {
        let treated = GroupSeries {
            pre: vec![2.0],
            post: vec![4.0],
        };
        let control = GroupSeries {
            pre: vec![2.0],
            post: vec![4.0],
        };
        let result = GroupSeries::estimate(&treated, &control).expect("estimate");
        assert!(result.estimate.abs() < f64::EPSILON);
    }

    #[test]
    fn empty_series_is_none() {
        let treated = GroupSeries {
            pre: vec![],
            post: vec![4.0],
        };
        let control = GroupSeries {
            pre: vec![2.0],
            post: vec![4.0],
        };
        assert!(GroupSeries::estimate(&treated, &control).is_none());
    }
}

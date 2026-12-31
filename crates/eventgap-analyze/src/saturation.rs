//! Crowding / saturation tracking (WORK-PROGRAM #91): formations
//! arriving *inside* an already-verified hypothesis mean the crowd
//! found it — the opportunity decays as competitors land.

use serde::{Deserialize, Serialize};

/// Crowding observation for one hypothesis key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Crowding {
    /// Hypothesis store key.
    pub hypothesis_key: String,
    /// SIC code watched.
    pub sic_code: String,
    /// Formations observed before verification (the baseline signal).
    pub baseline_formations: usize,
    /// Formations observed since verification.
    pub post_formations: usize,
}

/// Saturation ratio: post ÷ (post + baseline), 0.0 (empty field) ..
/// 1.0 (crowded). `None` when nothing observed at all.
#[must_use]
pub fn saturation(crowding: &Crowding) -> Option<f64> {
    let total = crowding.post_formations + crowding.baseline_formations;
    if total == 0 {
        return None;
    }
    Some(
        f64::from(u32::try_from(crowding.post_formations).ok()?)
            / f64::from(u32::try_from(total).ok()?),
    )
}

/// Decay multiplier for freshness/rank: 1.0 uncrowded, 0.5 at
/// saturation, floored at 0.2.
#[must_use]
pub fn rank_multiplier(saturation_ratio: f64) -> f64 {
    let multiplier = 1.0 - 0.5 * saturation_ratio.clamp(0.0, 1.0);
    multiplier.max(0.2)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{rank_multiplier, saturation, Crowding};

    #[test]
    fn saturation_bounds() {
        let empty = Crowding {
            hypothesis_key: "k".to_owned(),
            sic_code: "77330".to_owned(),
            baseline_formations: 0,
            post_formations: 0,
        };
        assert!(saturation(&empty).is_none());

        let crowded = Crowding {
            hypothesis_key: "k".to_owned(),
            sic_code: "77330".to_owned(),
            baseline_formations: 2,
            post_formations: 8,
        };
        let ratio = saturation(&crowded).expect("ratio");
        assert!((ratio - 0.8).abs() < 1e-9);
        assert!((rank_multiplier(ratio) - 0.6).abs() < 1e-9);
    }

    #[test]
    fn multiplier_floors_at_wide_open() {
        assert!((rank_multiplier(-5.0) - 1.0).abs() < 1e-9);
        assert!((rank_multiplier(1.0) - 0.5).abs() < 1e-9);
        assert!(rank_multiplier(f64::NAN) >= 0.2);
    }
}

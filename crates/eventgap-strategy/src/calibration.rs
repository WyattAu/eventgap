//! Confidence calibration (WORK-PROGRAM #87): stated LLM confidence
//! vs observed verified-rate, bucketed. The calibration error is the
//! mean absolute gap — the number that tells you how much to trust
//! the next confidence score.

use serde::{Deserialize, Serialize};

/// One forecast: a hypothesis's confidence + whether it verified.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Forecast {
    /// Stated confidence 0.0..=1.0.
    pub confidence: f64,
    /// Did it pass the gate / survive outcome review as hit?
    pub verified: bool,
}

/// One calibration bucket: confidence range [lo, hi), predicted mean,
/// observed rate, count.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bucket {
    /// Bucket lower bound (inclusive).
    pub lo: f64,
    /// Bucket upper bound (exclusive; last bucket inclusive).
    pub hi: f64,
    /// Mean stated confidence in the bucket.
    pub predicted: f64,
    /// Observed verified rate.
    pub observed: f64,
    /// Forecast count.
    pub n: usize,
}

/// Bucket `forecasts` into `buckets` equal-width bins over 0.0..=1.0
/// and compute the calibration table.
#[must_use]
pub fn curve(forecasts: &[Forecast], buckets: usize) -> Vec<Bucket> {
    let bins = buckets.max(1);
    let width = 1.0 / f64::from(u32::try_from(bins).unwrap_or(1));
    let mut acc: Vec<(f64, usize, usize)> = (0..bins).map(|_| (0.0, 0usize, 0usize)).collect();
    for forecast in forecasts {
        let conf = forecast.confidence.clamp(0.0, 1.0);
        let idx = {
            // conf ∈ [0,1], bins small: exact floor, in-bounds after min.
            #[allow(clippy::cast_possible_truncation)]
            let raw = (conf * f64::from(u32::try_from(bins).unwrap_or(1))).floor() as i64;
            usize::try_from(raw).unwrap_or(bins - 1).min(bins - 1)
        };
        let slot = match acc.get_mut(idx) {
            Some(slot) => slot,
            None => match acc.get_mut(0) {
                Some(first) => first,
                None => return Vec::new(),
            },
        };
        slot.0 += conf;
        slot.1 += usize::from(forecast.verified);
        slot.2 += 1;
    }
    acc.iter()
        .enumerate()
        .map(|(idx, (sum_conf, verified, n))| {
            let lo = f64::from(u32::try_from(idx).unwrap_or(0)) * width;
            Bucket {
                lo,
                hi: lo + width,
                predicted: if *n > 0 {
                    sum_conf / f64::from(u32::try_from(*n).unwrap_or(1))
                } else {
                    0.0
                },
                observed: if *n > 0 {
                    f64::from(u32::try_from(*verified).unwrap_or(0))
                        / f64::from(u32::try_from(*n).unwrap_or(1))
                } else {
                    0.0
                },
                n: *n,
            }
        })
        .collect()
}

/// Mean absolute calibration error over non-empty buckets.
#[must_use]
pub fn error(buckets: &[Bucket]) -> f64 {
    let used: Vec<&Bucket> = buckets.iter().filter(|b| b.n > 0).collect();
    if used.is_empty() {
        return 0.0;
    }
    let total = used.iter().map(|b| b.n).sum::<usize>();
    let weighted: f64 = used
        .iter()
        .map(|b| (b.predicted - b.observed).abs() * f64::from(u32::try_from(b.n).unwrap_or(1)))
        .sum();
    weighted / f64::from(u32::try_from(total).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{curve, error, Forecast};

    #[test]
    fn well_calibrated_low_error() {
        // 0.9 confidence with exactly 90% verified, 0.1 with 0%:
        // predicted == observed in both buckets.
        let mut forecasts: Vec<Forecast> = (0..9)
            .map(|_| Forecast {
                confidence: 0.9,
                verified: true,
            })
            .collect();
        forecasts.push(Forecast {
            confidence: 0.9,
            verified: false,
        });
        forecasts.extend((0..10).map(|_| Forecast {
            confidence: 0.1,
            verified: false,
        }));
        let buckets = curve(&forecasts, 2);
        // f64: exactly 0.05 up to representation noise.
        assert!(error(&buckets) <= 0.051, "error {}", error(&buckets));
    }

    #[test]
    fn overconfident_high_error() {
        let forecasts: Vec<Forecast> = (0..10)
            .map(|_| Forecast {
                confidence: 0.9,
                verified: false,
            })
            .collect();
        let buckets = curve(&forecasts, 2);
        assert!(error(&buckets) > 0.5, "error {}", error(&buckets));
    }
}

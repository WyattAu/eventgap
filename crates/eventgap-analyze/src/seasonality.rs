//! Seasonality decomposition (WORK-PROGRAM #86): per-bucket baseline
//! factors so a "formation spike" isn't just December or a Tuesday
//! effect. Deliberately naive (bucket-mean normalization) — enough to
//! discount seasonal noise, honest about being no STL.

use std::collections::BTreeMap;

/// Bucket key: `"wd:<0-6>"` (Monday=0) or `"m:<1-12>"` derived from a
/// civil date. Callers pick the granularity.
#[must_use]
pub fn weekday_bucket(days: i64) -> String {
    // Day 0 (1970-01-01) was a Thursday → Monday=0 offset of 3.
    let dow = (days + 3).rem_euclid(7);
    format!("wd:{dow}")
}

/// Month bucket from a `YYYY-MM-DD` string prefix.
#[must_use]
pub fn month_bucket(ymd: &str) -> String {
    match ymd.get(5..7) {
        Some(month) => format!("m:{month}"),
        None => "m:??".to_owned(),
    }
}

/// Compute per-bucket factors: count ÷ overall mean (1.0 = average
/// seasonal load). Buckets with no observations get 1.0 (neutral).
#[must_use]
pub fn factors(counts: &BTreeMap<String, f64>) -> BTreeMap<String, f64> {
    let total: f64 = counts.values().sum();
    let n = f64::from(u32::try_from(counts.len().max(1)).unwrap_or(1));
    let mean = total / n;
    counts
        .iter()
        .map(|(bucket, count)| {
            let factor = if mean > 0.0 { count / mean } else { 1.0 };
            (bucket.clone(), factor)
        })
        .collect()
}

/// Normalize an observed count by its bucket factor (inverse).
#[must_use]
pub fn normalize(count: f64, factor: f64) -> f64 {
    if factor > 0.0 {
        count / factor
    } else {
        count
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

    use super::{factors, month_bucket, normalize, weekday_bucket};
    use std::collections::BTreeMap;

    #[test]
    fn weekday_buckets_anchor_to_1970() {
        // 1970-01-01 (day 0) was Thursday (Mon=0 → 3).
        assert_eq!(weekday_bucket(0), "wd:3");
        // 1970-01-05 was Monday (day 4).
        assert_eq!(weekday_bucket(4), "wd:0");
    }

    #[test]
    fn month_bucket_from_ymd() {
        assert_eq!(month_bucket("2026-12-31"), "m:12");
        assert_eq!(month_bucket("bad"), "m:??");
    }

    #[test]
    fn heavy_bucket_discounts() {
        let mut counts = BTreeMap::new();
        counts.insert("wd:0".to_owned(), 3.0);
        counts.insert("wd:1".to_owned(), 1.0);
        let f = factors(&counts);
        let heavy = f.get("wd:0").expect("wd0");
        let light = f.get("wd:1").expect("wd1");
        assert!(heavy > light);
        // Normalizing the heavy bucket back yields the baseline.
        assert!((normalize(3.0, *heavy) - normalize(1.0, *light)).abs() < 1e-9);
    }
}

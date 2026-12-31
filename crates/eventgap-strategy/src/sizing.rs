//! Market sizing (WORK-PROGRAM #89): attach a revenue-pool estimate
//! to a hypothesis so ranking scores *magnitude*, not just existence.
//! Per-firm turnover baselines are a static table (ONS business
//! counts × mean turnover, coarse 2-digit SIC); the estimate is
//! honest about being an order-of-magnitude prior.

use serde::{Deserialize, Serialize};

/// Static baseline: mean annual turnover per firm (£) for 2-digit
/// SIC sections we actually watch. Source: ONS UK business counts +
/// approximate sector turnover (order-of-magnitude prior, not a
/// claim).
const TURNOVER_PER_FIRM_GBP: &[(&str, u64)] = &[
    ("10", 510_000),   // food manufacturing
    ("25", 780_000),   // fabricated metal products
    ("28", 1_100_000), // machinery & equipment
    ("41", 3_500_000), // construction of buildings
    ("43", 920_000),   // specialist construction
    ("46", 2_400_000), // wholesale trade
    ("47", 1_300_000), // retail trade
    ("52", 640_000),   // warehousing & transport support
    ("55", 880_000),   // accommodation
    ("56", 460_000),   // food & beverage service
    ("62", 420_000),   // computer programming (62012 is here)
    ("71", 540_000),   // architecture & engineering
    ("77", 380_000),   // rental & leasing (77330 generators here)
    ("80", 310_000),   // security
    ("81", 290_000),   // services to buildings
    ("96", 210_000),   // other personal services
];

/// Capture rate for a lean operator entering a gap (fraction of the
/// pool realistically reachable — small by design).
pub const CAPTURE_RATE: f64 = 0.01;

/// The sizing estimate, money as a Decimal string (£).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PoolEstimate {
    /// SIC the estimate is for.
    pub sic: String,
    /// Affected-firm count used.
    pub firms: usize,
    /// Estimated annual pool, £ (Decimal string).
    pub pool_gbp: String,
    /// Estimated reachable slice, £ (Decimal string).
    pub reachable_gbp: String,
}

/// Mean turnover for a SIC prefix (2-digit match, else the default
/// £400k small-operator baseline).
#[must_use]
pub fn turnover_per_firm(sic: &str) -> u64 {
    let prefix = sic.get(0..2).unwrap_or("");
    TURNOVER_PER_FIRM_GBP
        .iter()
        .find(|(code, _)| *code == prefix)
        .map_or(400_000, |(_, value)| *value)
}

/// Estimate the pool: firms × turnover, and the reachable slice.
/// Returns `None` when the firm count is 0 (no data, no claim).
#[must_use]
pub fn estimate(sic: &str, firms: usize) -> Option<PoolEstimate> {
    if firms == 0 {
        return None;
    }
    let per_firm = turnover_per_firm(sic);
    let pool = u128::from(per_firm) * u128::try_from(firms).ok()?;
    let per_mille = {
        // CAPTURE_RATE is the constant 0.01 → exactly 10 per-mille.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let computed = (CAPTURE_RATE * 1000.0) as u64;
        computed
    };
    let reachable = pool * u128::from(per_mille) / 1000;
    Some(PoolEstimate {
        sic: sic.to_owned(),
        firms,
        pool_gbp: pool.to_string(),
        reachable_gbp: reachable.to_string(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{estimate, turnover_per_firm};

    #[test]
    fn baselines_match_known_sics() {
        assert_eq!(turnover_per_firm("77330"), 380_000);
        assert_eq!(turnover_per_firm("62012"), 420_000);
        assert_eq!(turnover_per_firm("99999"), 400_000); // default
    }

    #[test]
    fn estimates_pool_and_reachable() {
        let sized = estimate("77", 100).expect("estimate");
        assert_eq!(sized.pool_gbp, "38000000");
        assert_eq!(sized.reachable_gbp, "380000");
        assert!(estimate("77", 0).is_none());
    }
}

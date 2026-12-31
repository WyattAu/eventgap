//! Lane budget allocation — ε-greedy bandit (WORK-PROGRAM #24): the
//! scrape budget follows measured lane hit-rates, with ε exploration
//! so a lane that goes quiet can recover.

use serde::{Deserialize, Serialize};

/// One lane's record: pulls (runs) and hits (verified opportunities
/// attributed to the lane).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaneStat {
    /// Lane id (matches manifest `source_id` prefixes).
    pub lane: String,
    /// Runs so far.
    pub pulls: usize,
    /// Verified opportunities attributed to this lane.
    pub hits: usize,
}

/// Allocate `budget` lane-slots by ε-greedy: (1−ε) of slots go to the
/// best empirical rate, ε are spread round-robin (exploration).
/// Deterministic — no RNG: the ε share rotates by `round`.
#[must_use]
pub fn allocate(
    lanes: &[LaneStat],
    budget: usize,
    epsilon: f64,
    round: usize,
) -> Vec<(String, usize)> {
    if lanes.is_empty() || budget == 0 {
        return Vec::new();
    }
    let epsilon = epsilon.clamp(0.0, 1.0);
    let idx_of = |alloc: &[(String, usize)], lane: &str| -> usize {
        alloc.iter().position(|(name, _)| name == lane).unwrap_or(0)
    };
    let ranked: Vec<&LaneStat> = lanes.iter().collect();
    let mut alloc: Vec<(String, usize)> = lanes.iter().map(|l| (l.lane.clone(), 0)).collect();

    let greedy = {
        // epsilon ∈ [0,1], budget small: the f64 product is exact and
        // the floor fits usize — the only f64→usize step in the file.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let slots =
            ((1.0 - epsilon) * f64::from(u32::try_from(budget).unwrap_or(u32::MAX))) as usize;
        slots.min(budget)
    };
    let best = ranked
        .iter()
        .max_by(|a, b| {
            let rate = |l: &LaneStat| {
                f64::from(u32::try_from(l.hits).unwrap_or(u32::MAX))
                    / f64::from(u32::try_from(l.pulls.max(1)).unwrap_or(1))
            };
            rate(a)
                .partial_cmp(&rate(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map_or("", |l| l.lane.as_str());
    if let Some(slot) = ranked
        .iter()
        .position(|l| l.lane == best)
        .and_then(|idx| alloc.get_mut(idx))
    {
        slot.1 += greedy;
    }
    // Explore: round-robin the remaining ε share starting at `round`.
    let mut remaining = budget.saturating_sub(greedy);
    let mut cursor = round % lanes.len();
    while remaining > 0 {
        let Some(lane) = ranked.get(cursor % ranked.len()) else {
            break;
        };
        let idx = idx_of(&alloc, &lane.lane);
        if let Some(slot) = alloc.get_mut(idx) {
            slot.1 += 1;
        }
        remaining -= 1;
        cursor += 1;
    }
    alloc.retain(|(_, slots)| *slots > 0);
    alloc
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{allocate, LaneStat};

    #[test]
    fn greedy_gets_majority() {
        let lanes = vec![
            LaneStat {
                lane: "a".to_owned(),
                pulls: 10,
                hits: 5,
            },
            LaneStat {
                lane: "b".to_owned(),
                pulls: 10,
                hits: 1,
            },
        ];
        let alloc = allocate(&lanes, 10, 0.2, 0);
        let a = alloc.iter().find(|(lane, _)| lane == "a").expect("a").1;
        let b = alloc.iter().find(|(lane, _)| lane == "b").expect("b").1;
        assert_eq!(a + b, 10);
        assert!(a > b, "winner should lead: a={a} b={b}");
    }

    #[test]
    fn exploration_rotates() {
        let lanes = vec![
            LaneStat {
                lane: "a".to_owned(),
                pulls: 10,
                hits: 5,
            },
            LaneStat {
                lane: "b".to_owned(),
                pulls: 10,
                hits: 0,
            },
            LaneStat {
                lane: "c".to_owned(),
                pulls: 10,
                hits: 0,
            },
        ];
        // Full exploration (ε=1) rotates the budget by round: round 0
        // starts at lane a, round 1 starts at lane b.
        let r0 = allocate(&lanes, 2, 1.0, 0);
        let r1 = allocate(&lanes, 2, 1.0, 1);
        assert_eq!(r0.first().expect("lane").0, "a");
        assert_eq!(r1.first().expect("lane").0, "b");
    }
}

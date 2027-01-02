//! Operational state payloads (WORK-PROGRAM #25/#26/#37/#99): per-lane
//! run history for half-life scheduling and data-quality auto-pause,
//! LLM token usage for budget envelopes, and analyze checkpoints for
//! crash-safe resumes. All payloads ride the estate.data v1 envelope
//! via [`crate::store::Store`].

use serde::{Deserialize, Serialize};

use crate::model::Hypothesis;

/// Number of per-lane run records kept in the lane-runs envelope
/// (the same 14-run window `scripts/self-audit.sh` audits).
pub const LANE_HISTORY_WINDOW: usize = 14;

/// One lane execution record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneRun {
    /// Day number (days since epoch) the lane ran.
    pub day: i64,
    /// Parsed items absorbed from the lane.
    pub items: usize,
    /// Items skipped (bad rows, unparseable dates, capped surplus).
    pub skipped: usize,
    /// Items dropped by a budget/item cap.
    #[serde(default)]
    pub capped: usize,
    /// Whether the lane ended in an error.
    #[serde(default)]
    pub error: bool,
}

/// Rolling history for one lane (envelope kind
/// `eventgap.lane-runs.v1`, keyed by lane id).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneHistory {
    /// Lane id (`gdelt:<query>`, `rss:<name>`, `ch:<sic>`, …).
    #[serde(default)]
    pub lane_id: String,
    /// Most recent runs, oldest first, bounded to
    /// [`LANE_HISTORY_WINDOW`].
    #[serde(default)]
    pub runs: Vec<LaneRun>,
}

impl LaneHistory {
    /// Append one run, trimming the window to
    /// [`LANE_HISTORY_WINDOW`] records.
    pub fn record(&mut self, run: LaneRun) {
        self.runs.push(run);
        if self.runs.len() > LANE_HISTORY_WINDOW {
            let excess = self.runs.len() - LANE_HISTORY_WINDOW;
            self.runs.drain(..excess);
        }
    }

    /// Day of the most recent run, if any.
    #[must_use]
    pub fn last_day(&self) -> Option<i64> {
        self.runs.last().map(|run| run.day)
    }

    /// Skip ratio over the window: skipped ÷ (items + skipped), `0.0`
    /// when the lane saw no rows (WORK-PROGRAM #101).
    #[must_use]
    pub fn skip_ratio(&self) -> f64 {
        let items: usize = self.runs.iter().map(|run| run.items).sum();
        let skipped: usize = self.runs.iter().map(|run| run.skipped).sum();
        let total = items + skipped;
        if total == 0 {
            0.0
        } else {
            let skipped_f = usize_to_f64(skipped);
            skipped_f / usize_to_f64(total)
        }
    }

    /// Number of trailing runs that produced zero items.
    #[must_use]
    pub fn silent_tail(&self) -> usize {
        self.runs
            .iter()
            .rev()
            .take_while(|run| run.items == 0)
            .count()
    }

    /// Half-life decayed item yield (WORK-PROGRAM #25): each run's
    /// items weighted by `0.5^(age / half_life_days)`.
    #[must_use]
    pub fn decayed_yield(&self, today: i64, half_life_days: i64) -> f64 {
        self.runs.iter().fold(0.0_f64, |acc, run| {
            let age = today.saturating_sub(run.day);
            acc + usize_to_f64(run.items) * half_life_weight(age, half_life_days)
        })
    }

    /// Half-life scheduling decision: productive lanes (positive
    /// decayed yield) are due daily; silent lanes back off
    /// exponentially (`2^silent_tail` days) up to `max_gap_days`.
    /// Lanes with no history are always due.
    #[must_use]
    pub fn is_due(&self, today: i64, half_life_days: i64, max_gap_days: i64) -> bool {
        let Some(last) = self.last_day() else {
            return true;
        };
        let gap = today.saturating_sub(last);
        let interval = if self.decayed_yield(today, half_life_days) > 0.0 {
            1
        } else {
            let shift = u32::try_from(self.silent_tail().min(6)).unwrap_or(6);
            let backoff = 1_i64.checked_shl(shift).unwrap_or(i64::MAX);
            backoff.min(max_gap_days.max(1))
        };
        gap >= interval
    }
}

/// Half-life weight: `0.5^(age_days / half_life_days)`, clamped to
/// `0.0..=1.0` for non-negative ages.
#[must_use]
pub fn half_life_weight(age_days: i64, half_life_days: i64) -> f64 {
    let half_life = i64_to_f64(half_life_days.max(1));
    let age = i64_to_f64(age_days.max(0));
    0.5_f64.powf(age / half_life)
}

/// Cumulative LLM token usage (envelope kind `eventgap.llm-usage.v1`,
/// keyed by day number; WORK-PROGRAM #37).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmUsage {
    /// Number of chat-completion calls.
    #[serde(default)]
    pub calls: u64,
    /// Prompt tokens reported by the relay.
    #[serde(default)]
    pub prompt_tokens: u64,
    /// Completion tokens reported by the relay.
    #[serde(default)]
    pub completion_tokens: u64,
    /// Total tokens reported by the relay (or prompt + completion).
    #[serde(default)]
    pub total_tokens: u64,
}

impl LlmUsage {
    /// Fold another usage record into this one (saturating).
    pub fn add(&mut self, other: Self) {
        self.calls = self.calls.saturating_add(other.calls);
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.completion_tokens = self
            .completion_tokens
            .saturating_add(other.completion_tokens);
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
    }
}

/// Checkpoint for one analyzed event (envelope kind
/// `eventgap.analyze-progress.v1`, keyed by event hash; WORK-PROGRAM
/// #99). A checkpoint is reused only when its fingerprint matches the
/// event's current provenance fingerprint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalyzeCheckpoint {
    /// Provenance fingerprint of the event snapshot at analysis time.
    pub fingerprint: u64,
    /// Store key + hypothesis pairs produced for this event.
    pub hypotheses: Vec<(String, Hypothesis)>,
}

fn usize_to_f64(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

fn i64_to_f64(value: i64) -> f64 {
    f64::from(i32::try_from(value).unwrap_or(i32::MAX))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{half_life_weight, LaneHistory, LaneRun, LlmUsage};

    fn run(day: i64, items: usize, skipped: usize) -> LaneRun {
        LaneRun {
            day,
            items,
            skipped,
            capped: 0,
            error: false,
        }
    }

    #[test]
    fn half_life_weight_halves_per_period() {
        assert!((half_life_weight(0, 14) - 1.0).abs() < 1e-12);
        assert!((half_life_weight(14, 14) - 0.5).abs() < 1e-12);
        assert!((half_life_weight(28, 14) - 0.25).abs() < 1e-12);
        // Negative age clamps to 1.0; non-positive half-life clamps to 1 day.
        assert!((half_life_weight(-5, 14) - 1.0).abs() < 1e-12);
        assert!((half_life_weight(1, 0) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn window_trims_and_skip_ratio_computes() {
        let mut history = LaneHistory {
            lane_id: "rss:x".to_owned(),
            runs: Vec::new(),
        };
        for day in 0..20 {
            history.record(run(day, 3, 1));
        }
        assert_eq!(history.runs.len(), super::LANE_HISTORY_WINDOW);
        assert_eq!(history.last_day(), Some(19));
        assert!((history.skip_ratio() - 0.25).abs() < 1e-12);
    }

    #[test]
    fn empty_history_is_due_and_zero_ratio() {
        let history = LaneHistory::default();
        assert!(history.is_due(20_000, 14, 14));
        assert!(history.skip_ratio().abs() < f64::EPSILON);
    }

    #[test]
    fn productive_lane_due_daily_silent_lane_backs_off() {
        let productive = LaneHistory {
            lane_id: "rss:a".to_owned(),
            runs: vec![run(20_000, 4, 0)],
        };
        assert!(!productive.is_due(20_000, 14, 14));
        assert!(productive.is_due(20_001, 14, 14));

        let mut silent = LaneHistory {
            lane_id: "rss:b".to_owned(),
            runs: vec![run(20_000, 0, 0), run(20_001, 0, 0)],
        };
        assert_eq!(silent.silent_tail(), 2);
        // After 2 silent runs the backoff is 4 days.
        assert!(!silent.is_due(20_004, 14, 14));
        assert!(silent.is_due(20_005, 14, 14));
        // Backoff is capped by max_gap_days.
        silent.runs = vec![run(20_000, 0, 0); 6];
        assert!(silent.is_due(20_008, 14, 7));
    }

    #[test]
    fn decayed_yield_weights_recent_runs() {
        let history = LaneHistory {
            lane_id: "gdelt:q".to_owned(),
            runs: vec![run(20_000, 8, 0)],
        };
        let today = 20_014;
        let yield_now = history.decayed_yield(today, 14);
        assert!((yield_now - 4.0).abs() < 1e-9);
    }

    #[test]
    fn usage_accumulates_saturating() {
        let mut usage = LlmUsage {
            calls: 1,
            prompt_tokens: 10,
            completion_tokens: 5,
            total_tokens: 15,
        };
        usage.add(LlmUsage {
            calls: 2,
            prompt_tokens: 20,
            completion_tokens: 10,
            total_tokens: 30,
        });
        assert_eq!(usage.calls, 3);
        assert_eq!(usage.total_tokens, 45);
    }
}

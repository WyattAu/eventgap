//! Half-life lane scheduling + data-quality auto-pause (WORK-PROGRAM
//! #25/#101). The lane-runs envelope (`eventgap.lane-runs.v1`) keeps a
//! bounded window of per-lane runs; this module turns that history
//! into a per-scrape decision:
//!
//! * **Paused** — the windowed skip ratio exceeds the configured
//!   threshold (data-quality auto-pause, #101).
//! * **Deferred** — the lane is not yet due by half-life scheduling
//!   (#25): productive lanes run daily, silent lanes back off
//!   exponentially up to `max_gap_days`.
//! * **Run** — everything else (including lanes with no history).

use std::collections::BTreeMap;

use eventgap_core::ops::{LaneHistory, LaneRun};

use crate::config::{IngestConfig, ScheduleConfig};
use crate::manifest::RunManifest;

/// Decision for one lane on one scrape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneDecision {
    /// Lane runs.
    Run,
    /// Not yet due (half-life backoff).
    Deferred,
    /// Paused for data quality (skip ratio over threshold).
    Paused,
}

/// Classify one lane from its history.
#[must_use]
pub fn lane_decision(
    lane_id: &str,
    history: &BTreeMap<String, LaneHistory>,
    today: i64,
    schedule: &ScheduleConfig,
) -> LaneDecision {
    let Some(entry) = history.get(lane_id) else {
        return LaneDecision::Run;
    };
    if entry.skip_ratio() > schedule.skip_ratio_pause() {
        // Paused lanes re-probe after `max_gap_days` so a fixed source
        // can recover; until then they are skipped.
        let last = entry.last_day().unwrap_or(today);
        if today.saturating_sub(last) < schedule.max_gap_days.max(1) {
            return LaneDecision::Paused;
        }
        return LaneDecision::Run;
    }
    if entry.is_due(today, schedule.half_life_days, schedule.max_gap_days) {
        LaneDecision::Run
    } else {
        LaneDecision::Deferred
    }
}

/// Filter a config down to the lanes due today; paused and deferred
/// lanes are reported so the run summary stays honest. A disabled
/// scheduler returns the config untouched.
#[must_use]
pub fn filter_config(
    config: &IngestConfig,
    history: &BTreeMap<String, LaneHistory>,
    today: i64,
) -> ScheduleOutcome {
    let mut outcome = ScheduleOutcome {
        config: config.clone(),
        paused: Vec::new(),
        deferred: Vec::new(),
    };
    if !config.schedule.enabled {
        return outcome;
    }
    let schedule = &config.schedule;
    let mut paused = Vec::new();
    let mut deferred = Vec::new();
    let mut cfg = config.clone();
    if cfg.gdelt.enabled {
        cfg.gdelt.queries = retain_lanes(
            std::mem::take(&mut cfg.gdelt.queries),
            |query| format!("gdelt:{query}"),
            history,
            today,
            schedule,
            &mut paused,
            &mut deferred,
        );
    }
    cfg.rss = retain_lanes(
        std::mem::take(&mut cfg.rss),
        |feed| format!("rss:{}", feed.name),
        history,
        today,
        schedule,
        &mut paused,
        &mut deferred,
    );
    if cfg.companies_house.enabled {
        cfg.companies_house.sic_codes = retain_lanes(
            std::mem::take(&mut cfg.companies_house.sic_codes),
            |sic| format!("ch:{sic}"),
            history,
            today,
            schedule,
            &mut paused,
            &mut deferred,
        );
    }
    if cfg.tenders.enabled {
        cfg.tenders.keywords = retain_lanes(
            std::mem::take(&mut cfg.tenders.keywords),
            |keyword| format!("tenders:{keyword}"),
            history,
            today,
            schedule,
            &mut paused,
            &mut deferred,
        );
    }
    if cfg.complaints.enabled
        && !keep(
            "complaints",
            history,
            today,
            schedule,
            &mut paused,
            &mut deferred,
        )
    {
        cfg.complaints.enabled = false;
    }
    cfg.open_data = retain_lanes(
        std::mem::take(&mut cfg.open_data),
        |lane| format!("od:{}", lane.name),
        history,
        today,
        schedule,
        &mut paused,
        &mut deferred,
    );
    outcome.config = cfg;
    outcome.paused = paused;
    outcome.deferred = deferred;
    outcome
}

/// Retain the lanes that pass [`keep`], recording paused/deferred ids.
fn retain_lanes<T>(
    items: Vec<T>,
    lane_id: impl Fn(&T) -> String,
    history: &BTreeMap<String, LaneHistory>,
    today: i64,
    schedule: &ScheduleConfig,
    paused: &mut Vec<String>,
    deferred: &mut Vec<String>,
) -> Vec<T> {
    items
        .into_iter()
        .filter(|item| keep(&lane_id(item), history, today, schedule, paused, deferred))
        .collect()
}

/// Keep predicate: record paused/deferred lanes and return whether the
/// lane should run.
fn keep(
    lane_id: &str,
    history: &BTreeMap<String, LaneHistory>,
    today: i64,
    schedule: &ScheduleConfig,
    paused: &mut Vec<String>,
    deferred: &mut Vec<String>,
) -> bool {
    match lane_decision(lane_id, history, today, schedule) {
        LaneDecision::Run => true,
        LaneDecision::Deferred => {
            deferred.push(lane_id.to_owned());
            false
        }
        LaneDecision::Paused => {
            paused.push(lane_id.to_owned());
            false
        }
    }
}

/// Result of applying lane scheduling to one scrape config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleOutcome {
    /// Config with only the lanes due today enabled.
    pub config: IngestConfig,
    /// Lanes paused for data quality (skip ratio over threshold).
    pub paused: Vec<String>,
    /// Lanes not yet due (half-life backoff).
    pub deferred: Vec<String>,
}

/// Fold one run manifest into lane history: one [`LaneRun`] per lane
/// that ran (errored lanes record `error = true`).
pub fn record_manifest(
    history: &mut BTreeMap<String, LaneHistory>,
    manifest: &RunManifest,
    day: i64,
) {
    for record in &manifest.sources {
        let entry = history
            .entry(record.source_id.clone())
            .or_insert_with(|| LaneHistory {
                lane_id: record.source_id.clone(),
                runs: Vec::new(),
            });
        entry.record(LaneRun {
            day,
            items: record.items,
            skipped: record.skipped,
            capped: record.capped,
            error: record.error.is_some(),
        });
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
    use super::{filter_config, lane_decision, record_manifest, LaneDecision};
    use crate::config::IngestConfig;
    use crate::manifest::{RunManifest, SourceRecord};
    use eventgap_core::ops::{LaneHistory, LaneRun};
    use std::collections::BTreeMap;

    fn config() -> IngestConfig {
        IngestConfig::parse(
            "[[rss]]\nname = \"good\"\nurl = \"https://a.test/rss\"\n\n[[rss]]\nname = \"noisy\"\nurl = \"https://b.test/rss\"\n\n[[rss]]\nname = \"quiet\"\nurl = \"https://c.test/rss\"\n",
        )
        .expect("config")
    }

    fn history(lane: &str, runs: Vec<LaneRun>) -> BTreeMap<String, LaneHistory> {
        let mut map = BTreeMap::new();
        map.insert(
            lane.to_owned(),
            LaneHistory {
                lane_id: lane.to_owned(),
                runs,
            },
        );
        map
    }

    #[test]
    fn fresh_lane_runs() {
        let history = BTreeMap::new();
        let cfg = config();
        assert_eq!(
            lane_decision("rss:good", &history, 20_000, &cfg.schedule),
            LaneDecision::Run
        );
    }

    #[test]
    fn high_skip_ratio_pauses_lane() {
        let history = history(
            "rss:noisy",
            vec![LaneRun {
                day: 19_999,
                items: 2,
                skipped: 8,
                capped: 0,
                error: false,
            }],
        );
        let outcome = filter_config(&config(), &history, 20_000);
        assert_eq!(outcome.paused, vec!["rss:noisy".to_owned()]);
        let names: Vec<&str> = outcome.config.rss.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["good", "quiet"]);
    }

    #[test]
    fn silent_lane_defers_then_backs_off() {
        let history = history(
            "rss:quiet",
            vec![LaneRun {
                day: 19_999,
                items: 0,
                skipped: 0,
                capped: 0,
                error: false,
            }],
        );
        let outcome = filter_config(&config(), &history, 20_000);
        assert_eq!(outcome.deferred, vec!["rss:quiet".to_owned()]);
        // Two days later the backoff (2 days after 1 silent run) has elapsed.
        let later = filter_config(&config(), &history, 20_001);
        assert!(later.deferred.is_empty());
    }

    #[test]
    fn scheduler_disabled_runs_everything() {
        let mut cfg = config();
        cfg.schedule.enabled = false;
        let history = history(
            "rss:noisy",
            vec![LaneRun {
                day: 19_999,
                items: 0,
                skipped: 10,
                capped: 0,
                error: false,
            }],
        );
        let outcome = filter_config(&cfg, &history, 20_000);
        assert!(outcome.paused.is_empty());
        assert_eq!(outcome.config.rss.len(), 3);
    }

    #[test]
    fn record_manifest_appends_lane_runs() {
        let manifest = RunManifest {
            scraped_at: "2026-12-30T00:00:00Z".to_owned(),
            sources: vec![SourceRecord {
                source_id: "rss:good".to_owned(),
                items: 3,
                skipped: 1,
                error: None,
                capped: 0,
            }],
            total_new: 3,
            total_items: 3,
            deferred: Vec::new(),
            breaker: None,
        };
        let mut map = BTreeMap::new();
        record_manifest(&mut map, &manifest, 20_000);
        let entry = map.get("rss:good").expect("recorded");
        assert_eq!(entry.runs.len(), 1);
        assert_eq!(entry.last_day(), Some(20_000));
    }
}

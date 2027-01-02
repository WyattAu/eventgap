//! Operational policy helpers (WORK-PROGRAM #25/#26/#35/#36/#100/#103):
//! kill switch, capacity preflight, clock-skew guard, retention
//! archive, lane-history persistence, and the digest footer.

use std::collections::BTreeMap;
use std::path::Path;

use eventgap_core::model::{Hypothesis, HypothesisStatus, Map};
use eventgap_core::ops::LaneHistory;
use eventgap_core::store::Store;
use eventgap_scrape::manifest::RunManifest;

use crate::{resolve_now, stamp_today};

/// Default skip-ratio auto-pause threshold (mirrors
/// `scripts/self-audit.sh`: 0.30).
const DEFAULT_SKIP_RATIO_PAUSE: f64 = 0.30;

/// Kill-switch check (WORK-PROGRAM #26): `EVENTGAP_KILL_SWITCH=1`
/// (also `true`/`yes`/`on`) or a `<state-dir>/KILL` file refuses
/// mutating/outbound runs before any network or store write.
///
/// # Errors
///
/// Returns the refusal message when the kill switch is active.
pub fn kill_switch_check(state_dir: &Path) -> Result<(), String> {
    let env_hit = std::env::var("EVENTGAP_KILL_SWITCH").is_ok_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    });
    if env_hit || state_dir.join("KILL").exists() {
        return Err(
            "kill switch active (EVENTGAP_KILL_SWITCH or <state-dir>/KILL) — run refused"
                .to_owned(),
        );
    }
    Ok(())
}

/// Capacity preflight (WORK-PROGRAM #103): refuse runs when the
/// state filesystem has < 100 MiB free (measured via `df -k`;
/// std has no statvfs).
pub(crate) fn capacity_ok(path: &Path) -> Result<bool, String> {
    let output = std::process::Command::new("df")
        .arg("-k")
        .arg(path)
        .output()
        .map_err(|error| format!("capacity check: {error}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let free_kib = text
        .lines()
        .nth(1)
        .and_then(|line| line.split_whitespace().nth(3))
        .and_then(|avail| avail.parse::<u64>().ok())
        .ok_or_else(|| "capacity check: unparseable df output".to_owned())?;
    Ok(free_kib >= 102_400) // 100 MiB
}

/// Clock-skew guard (WORK-PROGRAM #100): compare against the last
/// recorded wall clock; a backwards jump rots every expiry in the
/// ledger, so it is loud.
pub(crate) fn clock_guard(state_dir: &Path, today: i64) -> Result<Option<String>, String> {
    let store = Store::new(state_dir);
    let clock: Map<String> = store
        .load(eventgap_core::store::CLOCK_KIND)
        .map_err(|error| error.to_string())?;
    let previous = clock.get("last_day").and_then(|v| v.parse::<i64>().ok());
    let mut note = None;
    if let Some(previous) = previous {
        if today < previous {
            note = Some(format!("clock moved backwards: {previous} → {today}"));
            tracing::warn!("{}", note.clone().unwrap_or_default());
        }
    }
    let mut clock = clock;
    clock.insert("last_day".to_owned(), today.to_string());
    store
        .save(
            eventgap_core::store::CLOCK_KIND,
            &clock,
            &stamp_today(today),
        )
        .map_err(|error| error.to_string())?;
    Ok(note)
}

/// Archive (WORK-PROGRAM #36): move terminal-state hypotheses
/// (expired/hit/miss) older than `before_days` out of the live
/// envelope into `eventgap.archive.v1`. Retention without silence:
/// counts are reported.
///
/// # Errors
///
/// Store failures.
pub fn run_archive(state_dir: &Path, before_days: i64) -> Result<String, String> {
    kill_switch_check(state_dir)?;
    let store = Store::new(state_dir);
    let mut hypotheses = store.load_hypotheses().map_err(|error| error.to_string())?;
    let archived: Map<Hypothesis> = store
        .load(eventgap_core::store::ARCHIVE_KIND)
        .map_err(|error| error.to_string())?;
    let (today, stamp) = resolve_now(None)?;
    let cutoff = today.saturating_sub(before_days);
    let mut moved: Map<Hypothesis> = archived;
    let mut count = 0usize;
    let keys: Vec<String> = hypotheses
        .iter()
        .filter(|(_, hypothesis)| {
            hypothesis.expires_day < cutoff
                && matches!(
                    hypothesis.status,
                    HypothesisStatus::Expired | HypothesisStatus::Hit | HypothesisStatus::Miss
                )
        })
        .map(|(key, _)| key.clone())
        .collect();
    for key in &keys {
        if let Some(hypothesis) = hypotheses.remove(key) {
            moved.insert(key.clone(), hypothesis);
            count += 1;
        }
    }
    if count > 0 {
        store
            .save(eventgap_core::store::HYPOTHESES_KIND, &hypotheses, &stamp)
            .map_err(|error| error.to_string())?;
        store
            .save(eventgap_core::store::ARCHIVE_KIND, &moved, &stamp)
            .map_err(|error| error.to_string())?;
    }
    Ok(format!(
        "archive: {count} hypotheses moved ({} archived total)",
        moved.len()
    ))
}

/// Load the lane-runs history envelope (WORK-PROGRAM #25).
pub(crate) fn load_lane_history(state_dir: &Path) -> Result<BTreeMap<String, LaneHistory>, String> {
    Store::new(state_dir)
        .load(eventgap_core::store::LANE_RUNS_KIND)
        .map_err(|error| error.to_string())
}

/// Save the lane-runs history envelope.
pub(crate) fn save_lane_history(
    state_dir: &Path,
    history: &BTreeMap<String, LaneHistory>,
    stamp: &str,
) -> Result<(), String> {
    Store::new(state_dir)
        .save(eventgap_core::store::LANE_RUNS_KIND, history, stamp)
        .map_err(|error| error.to_string())
}

/// Latest run manifest from `<state-dir>/runs/` (lexicographic stamp
/// order — stamps are fixed-width UTC).
fn latest_manifest(state_dir: &Path) -> Option<RunManifest> {
    let runs_dir = state_dir.join("runs");
    let mut names: Vec<String> = std::fs::read_dir(runs_dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".manifest.json"))
        .collect();
    names.sort();
    let latest = names.last()?;
    estate_data_kit::load::<RunManifest>(
        &state_dir.join("runs").join(latest),
        eventgap_core::store::MANIFEST_KIND,
    )
    .ok()
    .flatten()
}

/// Digest footer (WORK-PROGRAM #35): transport breaker state + lane
/// health from the latest manifest and lane-runs history. `None` when
/// no scrape has run yet.
pub(crate) fn digest_footer(state_dir: &Path) -> Option<String> {
    let manifest = latest_manifest(state_dir)?;
    let mut parts = Vec::new();
    if let Some(breaker) = &manifest.breaker {
        parts.push(format!("breaker: {breaker}"));
    }
    let errored = manifest
        .sources
        .iter()
        .filter(|record| record.error.is_some())
        .count();
    let ok = manifest.sources.len().saturating_sub(errored);
    parts.push(format!(
        "last scrape: {} lanes ({ok} ok, {errored} error, {} deferred)",
        manifest.sources.len(),
        manifest.deferred.len()
    ));
    let threshold = std::env::var("EVENTGAP_SKIP_RATIO_PAUSE")
        .ok()
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or(DEFAULT_SKIP_RATIO_PAUSE);
    if let Ok(history) = load_lane_history(state_dir) {
        let paused: Vec<&str> = history
            .iter()
            .filter(|(_, entry)| entry.skip_ratio() > threshold)
            .map(|(lane_id, _)| lane_id.as_str())
            .collect();
        if !paused.is_empty() {
            parts.push(format!("paused: {}", paused.join(", ")));
        }
    }
    Some(parts.join(" · "))
}

//! Scrape orchestration: kill switch, capacity/clock guards, half-life
//! scheduling + data-quality auto-pause (#25/#101), item/lane budget
//! caps (#26/#111), and the lane-runs envelope.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use eventgap_core::store::{merge_items, Store};
use eventgap_scrape::config::IngestConfig;
use eventgap_scrape::run::{scrape_all, ScrapeOutcome};
use eventgap_scrape::schedule::{filter_config, record_manifest, ScheduleOutcome};
use eventgap_scrape::transport::{FetchKitFetcher, Fetcher};

use crate::policy::{
    capacity_ok, clock_guard, kill_switch_check, load_lane_history, save_lane_history,
};
use crate::{ch_auth_value, resolve_now};

/// Ingest every enabled lane that is due (REQ-EVG-005). Prints a lane
/// summary.
///
/// # Errors
///
/// Kill-switch, capacity, config, key-file, or store failures.
pub async fn run_scrape(
    config_path: &Path,
    state_dir: &Path,
    now_override: Option<&str>,
) -> Result<String, String> {
    kill_switch_check(state_dir)?;
    // WORK-PROGRAM #103: capacity preflight before any write.
    if !capacity_ok(state_dir)? {
        return Err(
            "scrape: <100MiB free on the state filesystem — free space and retry".to_owned(),
        );
    }
    let config = read_config(config_path)?;
    let (today, stamp) = resolve_now(now_override)?;
    // WORK-PROGRAM #100: loud backwards-clock detection.
    let clock_note = clock_guard(state_dir, today)?;
    // WORK-PROGRAM #25/#101: half-life scheduling + auto-pause filter.
    let history = load_lane_history(state_dir)?;
    let scheduled = filter_config(&config, &history, today);

    let fetcher: Arc<dyn Fetcher> = Arc::new(FetchKitFetcher::new());
    let mut outcome = scrape_all(&scheduled.config, fetcher, today, &stamp, &ch_auth_value()).await;
    let store = Store::new(state_dir);
    let parsed = outcome.items.len();
    let total = persist_items(&store, &mut outcome, &stamp)?;
    merge_deferred(&mut outcome, &scheduled);
    persist_manifest(state_dir, &outcome, &stamp)?;

    // WORK-PROGRAM #25: fold this run into the lane-runs envelope.
    let mut updated_history = history;
    record_manifest(&mut updated_history, &outcome.manifest, today);
    save_lane_history(state_dir, &updated_history, &stamp)?;

    Ok(summary(
        &outcome,
        &scheduled,
        parsed,
        total,
        clock_note.as_deref(),
    ))
}

/// Read and parse `sources.toml`.
fn read_config(config_path: &Path) -> Result<IngestConfig, String> {
    let text = std::fs::read_to_string(config_path).map_err(|error| format!("config: {error}"))?;
    IngestConfig::parse(&text).map_err(|error| error.to_string())
}

/// Merge scraped items into the items store; returns the new total.
fn persist_items(store: &Store, outcome: &mut ScrapeOutcome, stamp: &str) -> Result<usize, String> {
    let existing = store.load_items().map_err(|error| error.to_string())?;
    let items = std::mem::take(&mut outcome.items);
    let (merged, fresh) = merge_items(existing, items);
    outcome.manifest.total_new = fresh;
    outcome.manifest.total_items = merged.len();
    store
        .save(eventgap_core::store::ITEMS_KIND, &merged, stamp)
        .map_err(|error| error.to_string())?;
    Ok(merged.len())
}

/// Fold schedule deferrals into the manifest's deferred list (sorted,
/// deduped — deterministic).
fn merge_deferred(outcome: &mut ScrapeOutcome, scheduled: &ScheduleOutcome) {
    let mut deferred = scheduled.deferred.clone();
    deferred.extend(outcome.manifest.deferred.iter().cloned());
    deferred.sort();
    deferred.dedup();
    outcome.manifest.deferred = deferred;
}

/// Write the run manifest artifact under `<state-dir>/runs/`.
fn persist_manifest(state_dir: &Path, outcome: &ScrapeOutcome, stamp: &str) -> Result<(), String> {
    let runs_dir = state_dir.join("runs");
    std::fs::create_dir_all(&runs_dir).map_err(|error| format!("runs dir: {error}"))?;
    let manifest_name = stamp.replace([':', '-'], "");
    estate_data_kit::save_with_stamp(
        &runs_dir.join(format!("{manifest_name}.manifest.json")),
        eventgap_core::store::MANIFEST_KIND,
        &outcome.manifest,
        stamp,
    )
    .map_err(|error| error.to_string())
}

/// One-line scrape summary (lanes, items, pause/defer/clock notes).
fn summary(
    outcome: &ScrapeOutcome,
    scheduled: &ScheduleOutcome,
    parsed: usize,
    total: usize,
    clock_note: Option<&str>,
) -> String {
    let mut suffix = String::new();
    if !scheduled.paused.is_empty() {
        let _ = write!(
            suffix,
            ", {} paused [{}]",
            scheduled.paused.len(),
            scheduled.paused.join(", ")
        );
    }
    if !outcome.manifest.deferred.is_empty() {
        let _ = write!(
            suffix,
            ", {} deferred [{}]",
            outcome.manifest.deferred.len(),
            outcome.manifest.deferred.join(", ")
        );
    }
    if let Some(note) = clock_note {
        let _ = write!(suffix, " ⚠ {note}");
    }
    format!(
        "scrape: {} lanes ran, {parsed} items parsed, {} new, {total} total{suffix}",
        outcome.manifest.sources.len(),
        outcome.manifest.total_new,
    )
}

//! The ingest runner: executes every enabled lane against one
//! fetcher, collects items plus a manifest (REQ-EVG-005).
//!
//! Lanes run **concurrently** (WORK-PROGRAM #49) — HTTP waits are the
//! hot path — but results are folded in fixed config order, so the
//! output stays byte-deterministic. Budget caps (WORK-PROGRAM #26)
//! bound lane count and item counts; capped surplus is surfaced in
//! the manifest, never silently dropped (#111).

use std::sync::Arc;

use crate::ch_diff;
use crate::complaints;
use crate::config::{BudgetConfig, IngestConfig};
use crate::gdelt;
use crate::lanes;
use crate::manifest::{RunManifest, SourceRecord};
use crate::rss;
use crate::tenders;
use crate::transport::{Fetcher, Method, ScrapeError};
use eventgap_core::model::RawItem;

/// One lane task's result: parsed items + skipped count, or the
/// transport/parse error.
type LaneResult = Result<(Vec<RawItem>, usize), ScrapeError>;

/// A spawned lane: id + join handle.
type SpawnedLane = (String, tokio::task::JoinHandle<LaneResult>);

/// Outcome of one ingest run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrapeOutcome {
    /// All items from all lanes (may contain duplicates across
    /// queries; the store merge deduplicates by external key).
    pub items: Vec<RawItem>,
    /// The manifest for this run.
    pub manifest: RunManifest,
}

impl ScrapeOutcome {
    /// Fold one lane's items in and record its manifest row, applying
    /// the per-lane and total item caps (#111).
    fn absorb(
        &mut self,
        source_id: String,
        mut items: Vec<RawItem>,
        mut skipped: usize,
        error: Option<String>,
        budget: &BudgetConfig,
    ) {
        let mut capped = 0usize;
        if error.is_none() {
            if budget.max_items_per_lane > 0 && items.len() > budget.max_items_per_lane {
                capped += items.len() - budget.max_items_per_lane;
                items.truncate(budget.max_items_per_lane);
            }
            if budget.max_items_total > 0 {
                let remaining = budget.max_items_total.saturating_sub(self.items.len());
                if items.len() > remaining {
                    capped += items.len() - remaining;
                    items.truncate(remaining);
                }
            }
        }
        skipped += capped;
        let count = if error.is_none() { items.len() } else { 0 };
        self.items.extend(items);
        self.manifest.total_items += count;
        self.manifest.total_new += count;
        self.manifest.sources.push(SourceRecord {
            source_id,
            items: count,
            skipped,
            error,
            capped,
        });
    }

    /// Record a lane deferred by a budget cap (#26).
    fn defer(&mut self, lane_id: String) {
        self.manifest.deferred.push(lane_id);
    }
}

/// True when the lane budget has room (0 = unlimited).
fn under_lane_cap(launched: usize, max_lanes: usize) -> bool {
    max_lanes == 0 || launched < max_lanes
}

/// Run every enabled lane concurrently (deterministic fold). `ch_auth`
/// is the CH basic-auth header value (empty when the lane is off or
/// unauthenticated — an empty auth with the lane on yields 401s
/// recorded in the manifest). Per-lane errors are captured in the
/// manifest, never fatal. Lanes beyond `config.budget.max_lanes` are
/// deferred and recorded in `manifest.deferred`.
pub async fn scrape_all(
    config: &IngestConfig,
    fetcher: Arc<dyn Fetcher>,
    today: i64,
    scraped_at: &str,
    ch_auth: &str,
) -> ScrapeOutcome {
    let mut outcome = ScrapeOutcome {
        manifest: RunManifest {
            scraped_at: scraped_at.to_owned(),
            sources: Vec::new(),
            total_new: 0,
            total_items: 0,
            deferred: Vec::new(),
            breaker: None,
        },
        items: Vec::new(),
    };

    // Launch all lane tasks first; fold in launch (config) order.
    let mut launched = 0usize;
    let mut lanes: Vec<SpawnedLane> = Vec::new();
    launch_gdelt(
        config,
        &fetcher,
        today,
        &mut launched,
        &mut lanes,
        &mut outcome.manifest.deferred,
    );
    launch_rss(
        config,
        &fetcher,
        today,
        &mut launched,
        &mut lanes,
        &mut outcome.manifest.deferred,
    );
    launch_ch(
        config,
        ch_auth,
        &fetcher,
        today,
        &mut launched,
        &mut lanes,
        &mut outcome.manifest.deferred,
    );
    launch_tenders(
        config,
        &fetcher,
        today,
        &mut launched,
        &mut lanes,
        &mut outcome.manifest.deferred,
    );
    for (lane, handle) in lanes {
        absorb_join(&mut outcome, lane, handle.await, &config.budget);
    }

    run_complaints(config, &mut outcome, today, &mut launched, &config.budget);
    // Generic open-data lanes (licence-gated, REQ-EVG-011): a lane
    // refused by the gate records a manifest error and never fetches.
    let terms_override = std::env::var("EVENTGAP_ALLOW_TERMS_LANE").unwrap_or_default();
    let mut deferred = std::mem::take(&mut outcome.manifest.deferred);
    let tasks = open_data_tasks(
        config,
        &fetcher,
        today,
        &terms_override,
        &mut launched,
        &mut deferred,
    );
    outcome.manifest.deferred = deferred;
    for (lane_id, task) in tasks {
        match task {
            Ok(handle) => absorb_join(&mut outcome, lane_id, handle.await, &config.budget),
            Err(reason) => outcome.absorb(lane_id, Vec::new(), 0, Some(reason), &config.budget),
        }
    }
    outcome.manifest.breaker = fetcher.breaker_state();
    outcome
}

/// Absorb one joined lane task into the outcome.
fn absorb_join(
    outcome: &mut ScrapeOutcome,
    lane: String,
    joined: Result<LaneResult, tokio::task::JoinError>,
    budget: &BudgetConfig,
) {
    match joined {
        Ok(Ok((items, skipped))) => outcome.absorb(lane, items, skipped, None, budget),
        Ok(Err(error)) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string()), budget),
        Err(join_error) => outcome.absorb(
            lane,
            Vec::new(),
            0,
            Some(format!("lane task: {join_error}")),
            budget,
        ),
    }
}

/// Spawn GDELT query lanes.
fn launch_gdelt(
    config: &IngestConfig,
    fetcher: &Arc<dyn Fetcher>,
    today: i64,
    launched: &mut usize,
    lanes: &mut Vec<SpawnedLane>,
    deferred: &mut Vec<String>,
) {
    if !config.gdelt.enabled {
        return;
    }
    for query in &config.gdelt.queries {
        let lane_id = format!("gdelt:{query}");
        if !under_lane_cap(*launched, config.budget.max_lanes) {
            deferred.push(lane_id);
            continue;
        }
        let url = gdelt::article_url(query, &config.gdelt.timespan, config.gdelt.maxrecords);
        let fetcher = Arc::clone(fetcher);
        *launched += 1;
        lanes.push((
            lane_id,
            tokio::spawn(async move {
                let body = fetcher.fetch_text(Method::Get, &url, &[], None).await?;
                gdelt::parse_articles(&body, today)
            }),
        ));
    }
}

/// Spawn RSS/Atom feed lanes.
fn launch_rss(
    config: &IngestConfig,
    fetcher: &Arc<dyn Fetcher>,
    today: i64,
    launched: &mut usize,
    lanes: &mut Vec<SpawnedLane>,
    deferred: &mut Vec<String>,
) {
    for feed in &config.rss {
        let lane_id = format!("rss:{}", feed.name);
        if !under_lane_cap(*launched, config.budget.max_lanes) {
            deferred.push(lane_id);
            continue;
        }
        let fetcher = Arc::clone(fetcher);
        let name = feed.name.clone();
        let url = feed.url.clone();
        *launched += 1;
        lanes.push((
            lane_id,
            tokio::spawn(async move {
                let body = fetcher.fetch_text(Method::Get, &url, &[], None).await?;
                rss::parse_feed(&name, &body, today)
            }),
        ));
    }
}

/// Spawn Companies House SIC lanes (requires auth).
fn launch_ch(
    config: &IngestConfig,
    ch_auth: &str,
    fetcher: &Arc<dyn Fetcher>,
    today: i64,
    launched: &mut usize,
    lanes: &mut Vec<SpawnedLane>,
    deferred: &mut Vec<String>,
) {
    if !config.companies_house.enabled || ch_auth.is_empty() {
        return;
    }
    let from_day = today.saturating_sub(i64::from(config.companies_house.lookback_days));
    for sic in &config.companies_house.sic_codes {
        let lane_id = format!("ch:{sic}");
        if !under_lane_cap(*launched, config.budget.max_lanes) {
            deferred.push(lane_id);
            continue;
        }
        let fetcher = Arc::clone(fetcher);
        let sic = sic.clone();
        let auth = ch_auth.to_owned();
        *launched += 1;
        lanes.push((
            lane_id,
            tokio::spawn(async move {
                let companies =
                    ch_diff::formations(fetcher.as_ref(), &auth, &sic, from_day, today).await?;
                Ok((ch_diff::companies_to_items(&companies, &sic, today), 0usize))
            }),
        ));
    }
}

/// Spawn the tenders lanes (WORK-PROGRAM #71: award notices ride the
/// same API with a type filter — configure via `keywords` + a future
/// `kinds` field; v0 searches all notice types).
fn launch_tenders(
    config: &IngestConfig,
    fetcher: &Arc<dyn Fetcher>,
    today: i64,
    launched: &mut usize,
    lanes: &mut Vec<SpawnedLane>,
    deferred: &mut Vec<String>,
) {
    if !config.tenders.enabled {
        return;
    }
    for keyword in &config.tenders.keywords {
        let lane_id = format!("tenders:{keyword}");
        if !under_lane_cap(*launched, config.budget.max_lanes) {
            deferred.push(lane_id);
            continue;
        }
        let fetcher = Arc::clone(fetcher);
        let keyword = keyword.clone();
        *launched += 1;
        lanes.push((
            lane_id,
            tokio::spawn(async move {
                let (notices, skipped) = tenders::search(fetcher.as_ref(), &keyword).await?;
                Ok((tenders::notices_to_items(&notices, today), skipped))
            }),
        ));
    }
}

/// Run the local complaints lane (no spawn needed).
fn run_complaints(
    config: &IngestConfig,
    outcome: &mut ScrapeOutcome,
    today: i64,
    launched: &mut usize,
    budget: &BudgetConfig,
) {
    if !config.complaints.enabled {
        return;
    }
    let lane = "complaints".to_owned();
    if !under_lane_cap(*launched, config.budget.max_lanes) {
        outcome.defer(lane);
        return;
    }
    *launched += 1;
    let loaded = match config.complaints.path.as_deref() {
        Some(path) => complaints::load_findings(std::path::Path::new(path), today)
            .map(|items| (items, 0usize)),
        None => Ok((Vec::new(), 0usize)),
    };
    match loaded {
        Ok((items, skipped)) => outcome.absorb(lane, items, skipped, None, budget),
        Err(error) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string()), budget),
    }
}

/// Spawn one task per open-data lane; `Err(reason)` marks a
/// licence-gate refusal (the lane never fetches). Lanes beyond the
/// budget cap are recorded in `deferred` and never spawn.
fn open_data_tasks(
    config: &IngestConfig,
    fetcher: &Arc<dyn Fetcher>,
    today: i64,
    terms_override: &str,
    launched: &mut usize,
    deferred: &mut Vec<String>,
) -> Vec<(String, Result<tokio::task::JoinHandle<LaneResult>, String>)> {
    let mut tasks = Vec::new();
    for lane in &config.open_data {
        let lane_id = format!("od:{}", lane.name);
        if !under_lane_cap(*launched, config.budget.max_lanes) {
            deferred.push(lane_id);
            continue;
        }
        if let Err(error) = lanes::check_licence(&lane.name, terms_override == lane.name) {
            tasks.push((lane_id, Err(error.to_string())));
            continue;
        }
        let fetcher = Arc::clone(fetcher);
        let lane = lane.clone();
        let mut headers = Vec::new();
        if let Some(env_name) = &lane.auth_env {
            if let Ok(key) = std::env::var(env_name) {
                if !key.trim().is_empty() {
                    headers.push(("authorization".to_owned(), format!("Bearer {key}")));
                }
            }
        }
        *launched += 1;
        tasks.push((
            lane_id,
            Ok(tokio::spawn(async move {
                let body = fetcher
                    .fetch_text(Method::Get, &lane.url, &headers, None)
                    .await?;
                lanes::parse_lane(&lane, &body, today)
            })),
        ));
    }
    tasks
}

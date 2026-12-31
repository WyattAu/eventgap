//! The ingest runner: executes every enabled lane against one
//! fetcher, collects items plus a manifest (REQ-EVG-005).
//!
//! Lanes run **concurrently** (WORK-PROGRAM #49) — HTTP waits are the
//! hot path — but results are folded in fixed config order, so the
//! output stays byte-deterministic.

use std::sync::Arc;

use crate::ch_diff;
use crate::complaints;
use crate::config::IngestConfig;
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
    /// Fold one lane's items in and record its manifest row.
    fn absorb(
        &mut self,
        source_id: String,
        items: Vec<RawItem>,
        skipped: usize,
        error: Option<String>,
    ) {
        let count = if error.is_none() { items.len() } else { 0 };
        self.items.extend(items);
        self.manifest.total_items += count;
        self.manifest.total_new += count;
        self.manifest.sources.push(SourceRecord {
            source_id,
            items: count,
            skipped,
            error,
        });
    }
}

/// Run every enabled lane concurrently (deterministic fold). `ch_auth`
/// is the CH basic-auth header value (empty when the lane is off or
/// unauthenticated — an empty auth with the lane on yields 401s
/// recorded in the manifest). Per-lane errors are captured in the
/// manifest, never fatal.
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
        },
        items: Vec::new(),
    };

    // Launch all lane tasks first; fold in launch (config) order.
    let mut lanes: Vec<(String, tokio::task::JoinHandle<LaneResult>)> = Vec::new();

    if config.gdelt.enabled {
        for query in &config.gdelt.queries {
            let url = gdelt::article_url(query, &config.gdelt.timespan, config.gdelt.maxrecords);
            let fetcher = Arc::clone(&fetcher);
            lanes.push((
                format!("gdelt:{query}"),
                tokio::spawn(async move {
                    let body = fetcher.fetch_text(Method::Get, &url, &[], None).await?;
                    gdelt::parse_articles(&body, today)
                }),
            ));
        }
    }

    for feed in &config.rss {
        let fetcher = Arc::clone(&fetcher);
        let name = feed.name.clone();
        let url = feed.url.clone();
        lanes.push((
            format!("rss:{name}"),
            tokio::spawn(async move {
                let body = fetcher.fetch_text(Method::Get, &url, &[], None).await?;
                rss::parse_feed(&name, &body, today)
            }),
        ));
    }

    if config.companies_house.enabled && !ch_auth.is_empty() {
        let from_day = today.saturating_sub(i64::from(config.companies_house.lookback_days));
        for sic in &config.companies_house.sic_codes {
            let fetcher = Arc::clone(&fetcher);
            let sic = sic.clone();
            let auth = ch_auth.to_owned();
            lanes.push((
                format!("ch:{sic}"),
                tokio::spawn(async move {
                    let companies =
                        ch_diff::formations(fetcher.as_ref(), &auth, &sic, from_day, today).await?;
                    Ok((ch_diff::companies_to_items(&companies, &sic, today), 0usize))
                }),
            ));
        }
    }
    append_tender_lanes(&mut lanes, config, &fetcher, today);

    for (lane, handle) in lanes {
        match handle.await {
            Ok(Ok((items, skipped))) => outcome.absorb(lane, items, skipped, None),
            Ok(Err(error)) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string())),
            Err(join_error) => outcome.absorb(
                lane,
                Vec::new(),
                0,
                Some(format!("lane task: {join_error}")),
            ),
        }
    }

    if config.complaints.enabled {
        let lane = "complaints".to_owned();
        let loaded = match config.complaints.path.as_deref() {
            Some(path) => complaints::load_findings(std::path::Path::new(path), today)
                .map(|items| (items, 0usize)),
            None => Ok((Vec::new(), 0usize)),
        };
        match loaded {
            Ok((items, skipped)) => outcome.absorb(lane, items, skipped, None),
            Err(error) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string())),
        }
    }

    // Generic open-data lanes (licence-gated, REQ-EVG-011): a lane
    // refused by the gate records a manifest error and never fetches.
    let terms_override = std::env::var("EVENTGAP_ALLOW_TERMS_LANE").unwrap_or_default();
    for (lane_id, task) in open_data_tasks(config, &fetcher, today, &terms_override) {
        match task {
            Ok(handle) => match handle.await {
                Ok(Ok((items, skipped))) => outcome.absorb(lane_id, items, skipped, None),
                Ok(Err(error)) => outcome.absorb(lane_id, Vec::new(), 0, Some(error.to_string())),
                Err(join_error) => outcome.absorb(
                    lane_id,
                    Vec::new(),
                    0,
                    Some(format!("lane task: {join_error}")),
                ),
            },
            Err(reason) => outcome.absorb(lane_id, Vec::new(), 0, Some(reason)),
        }
    }

    outcome
}

/// Spawn the tenders lanes (WORK-PROGRAM #71: award notices ride the
/// same API with a type filter — configure via `keywords` + a future
/// `kinds` field; v0 searches all notice types).
fn append_tender_lanes(
    lanes: &mut Vec<(String, tokio::task::JoinHandle<LaneResult>)>,
    config: &IngestConfig,
    fetcher: &Arc<dyn Fetcher>,
    today: i64,
) {
    if !config.tenders.enabled {
        return;
    }
    for keyword in &config.tenders.keywords {
        let fetcher = Arc::clone(fetcher);
        let keyword = keyword.clone();
        lanes.push((
            format!("tenders:{keyword}"),
            tokio::spawn(async move {
                let (notices, skipped) = tenders::search(fetcher.as_ref(), &keyword).await?;
                Ok((tenders::notices_to_items(&notices, today), skipped))
            }),
        ));
    }
}

/// Spawn one task per open-data lane; `Err(reason)` marks a
/// licence-gate refusal (the lane never fetches).
fn open_data_tasks(
    config: &IngestConfig,
    fetcher: &Arc<dyn Fetcher>,
    today: i64,
    terms_override: &str,
) -> Vec<(String, Result<tokio::task::JoinHandle<LaneResult>, String>)> {
    let mut tasks = Vec::new();
    for lane in &config.open_data {
        let lane_id = format!("od:{}", lane.name);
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

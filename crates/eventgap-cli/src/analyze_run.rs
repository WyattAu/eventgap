//! Analyze orchestration (REQ-EVG-003/004/007; WORK-PROGRAM #37/#50/#99):
//! concurrent hypothesis generation bounded by a semaphore, with
//! per-event checkpointing and per-day LLM call/token budget caps.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eventgap_analyze::checkpoint::{event_fingerprint, is_fresh};
use eventgap_analyze::cluster::{self, ClusterConfig};
use eventgap_analyze::gate::gate;
use eventgap_analyze::hypothesize::{self, HypothesisContext, Hypothesizer};
use eventgap_analyze::verify::{cross_verify, VerifyConfig};
use eventgap_core::model::{key_for, Event, Hypothesis, HypothesisStatus, ItemId, RawItem};
use eventgap_core::ops::{AnalyzeCheckpoint, LlmUsage};
use eventgap_core::store::{
    Store, ANALYZE_PROGRESS_KIND, EVENTS_KIND, HYPOTHESES_KIND, LLM_USAGE_KIND,
};
use eventgap_scrape::config::IngestConfig;
use eventgap_scrape::transport::{FetchKitFetcher, Fetcher};

use crate::policy::kill_switch_check;
use crate::{ch_auth_value, resolve_hypothesizer, resolve_now};

/// Store key + hypothesis pairs for one event.
type EventHypotheses = Vec<(String, Hypothesis)>;

/// Completed analyze job: `(event_hash, fingerprint, hypotheses)`.
type EventJobDone = (u64, u64, EventHypotheses);

/// One analyze job's result; `Ok(None)` = skipped for budget.
type EventJobOutcome = Option<EventJobDone>;

/// Items indexed by their typed id.
type ItemIndex = BTreeMap<ItemId, RawItem>;

/// Clustered events + their member-item index.
type ClusteredItems = (Vec<Event>, ItemIndex);

/// Per-day LLM budget state shared across analyze tasks.
struct BudgetState {
    usage: LlmUsage,
    max_calls: u64,
    max_tokens: u64,
}

impl BudgetState {
    /// Reserve one call slot before dispatch (atomic under the lock,
    /// so concurrent tasks can never overshoot `max_calls`).
    fn reserve_call(&mut self) -> Result<(), String> {
        if self.max_calls > 0 && self.usage.calls >= self.max_calls {
            return Err(format!(
                "llm call budget exhausted: {}/{} calls today",
                self.usage.calls, self.max_calls
            ));
        }
        if self.max_tokens > 0 && self.usage.total_tokens >= self.max_tokens {
            return Err(format!(
                "llm token budget exhausted: {}/{} tokens today",
                self.usage.total_tokens, self.max_tokens
            ));
        }
        self.usage.calls = self.usage.calls.saturating_add(1);
        Ok(())
    }

    /// Record reported token usage (the call itself was reserved).
    fn record(&mut self, usage: Option<LlmUsage>) {
        if let Some(usage) = usage {
            self.usage.prompt_tokens = self.usage.prompt_tokens.saturating_add(usage.prompt_tokens);
            self.usage.completion_tokens = self
                .usage
                .completion_tokens
                .saturating_add(usage.completion_tokens);
            self.usage.total_tokens = self.usage.total_tokens.saturating_add(usage.total_tokens);
        }
    }
}

/// Cloneable per-job context handed to each spawned analyze task.
#[derive(Clone)]
struct JobContext {
    hypothesizer: Arc<dyn Hypothesizer>,
    fetcher: Arc<dyn Fetcher>,
    verify_config: VerifyConfig,
    ch_auth: String,
    today: i64,
    budget: Arc<Mutex<BudgetState>>,
    exhausted: Arc<AtomicBool>,
}

/// Persisted analyze context (store + checkpoint + usage bookkeeping).
struct AnalyzeContext {
    jobs: JobContext,
    store: Store,
    stamp: String,
}

/// Cluster + hypothesize + verify + gate (REQ-EVG-003/004/007).
///
/// # Errors
///
/// Kill-switch, config, key, store, or LLM-seam failures.
pub async fn run_analyze(
    config_path: &Path,
    state_dir: &Path,
    now_override: Option<&str>,
    fake: bool,
    llm_key_file: Option<&Path>,
) -> Result<String, String> {
    kill_switch_check(state_dir)?;
    let (today, stamp) = resolve_now(now_override)?;
    let store = Store::new(state_dir);
    let Some((events, by_id)) = load_and_cluster(&store, &stamp)? else {
        return Ok("analyze: item store empty — run scrape first".to_owned());
    };
    let config = load_config(config_path);
    let fetcher: Arc<dyn Fetcher> = Arc::new(FetchKitFetcher::new());
    let hypothesizer: Arc<dyn Hypothesizer> =
        resolve_hypothesizer(fake, llm_key_file, Arc::clone(&fetcher))?;
    let (verify_config, ch_auth) = verify_setup(&config);

    // WORK-PROGRAM #99: per-event checkpoints; #37: per-day usage.
    let mut progress: BTreeMap<String, AnalyzeCheckpoint> = store
        .load(ANALYZE_PROGRESS_KIND)
        .map_err(|error| error.to_string())?;
    let mut usage_map: BTreeMap<String, LlmUsage> = store
        .load(LLM_USAGE_KIND)
        .map_err(|error| error.to_string())?;
    let day_key = today.to_string();
    let day_usage = usage_map.get(&day_key).copied().unwrap_or_default();
    let budget = Arc::new(Mutex::new(BudgetState {
        usage: day_usage,
        max_calls: config.budget.max_llm_calls,
        max_tokens: config.budget.max_llm_tokens,
    }));
    let exhausted = Arc::new(AtomicBool::new(false));
    let ctx = AnalyzeContext {
        jobs: JobContext {
            hypothesizer,
            fetcher,
            verify_config,
            ch_auth,
            today,
            budget: Arc::clone(&budget),
            exhausted: Arc::clone(&exhausted),
        },
        store: store.clone(),
        stamp: stamp.clone(),
    };

    let result = analyze_events(&events, &by_id, &mut progress, &ctx).await;
    // Usage is persisted even when a task failed — spend is never lost.
    let spent = match budget.lock() {
        Ok(state) => state.usage,
        Err(_) => day_usage,
    };
    usage_map.insert(day_key, spent);
    store
        .save(LLM_USAGE_KIND, &usage_map, &stamp)
        .map_err(|error| error.to_string())?;
    let (per_event, reused) = result?;
    let (proposed, verified) = merge_hypotheses(&store, &events, per_event, &stamp)?;
    let budget_note = if exhausted.load(Ordering::Relaxed) {
        " ⚠ llm budget exhausted — remaining events skipped"
    } else {
        ""
    };
    Ok(format!(
        "analyze: {} events ({reused} from checkpoint), {proposed} hypotheses proposed, {verified} verified, {} calls, {} tokens{budget_note}",
        events.len(),
        spent.calls,
        spent.total_tokens,
    ))
}

/// Load items and cluster them into events; `None` when the item store
/// is empty.
fn load_and_cluster(store: &Store, stamp: &str) -> Result<Option<ClusteredItems>, String> {
    let items = store.load_items().map_err(|error| error.to_string())?;
    if items.is_empty() {
        return Ok(None);
    }
    // WORK-PROGRAM #47: one id-keyed map instead of per-event scans.
    let by_id: ItemIndex = items
        .values()
        .cloned()
        .map(|item| (item.id, item))
        .collect();
    let item_vec: Vec<RawItem> = items.values().cloned().collect();
    let events = cluster::cluster(&item_vec, &ClusterConfig::default());
    let event_map = cluster::events_to_map(events.clone());
    store
        .save(EVENTS_KIND, &event_map, stamp)
        .map_err(|error| error.to_string())?;
    Ok(Some((events, by_id)))
}

/// Parse the config (defaults when absent/malformed) and derive the
/// cross-verify settings.
fn load_config(config_path: &Path) -> IngestConfig {
    let text = std::fs::read_to_string(config_path).unwrap_or_default();
    IngestConfig::parse(&text).unwrap_or_default()
}

/// Cross-verify configuration + CH auth header.
fn verify_setup(config: &IngestConfig) -> (VerifyConfig, String) {
    let verify_config = VerifyConfig {
        enable_formations: config.companies_house.enabled,
        enable_tenders: config.tenders.enabled,
        lookback_days: i64::from(config.companies_house.lookback_days),
    };
    let ch_auth = if config.companies_house.enabled {
        ch_auth_value()
    } else {
        String::new()
    };
    (verify_config, ch_auth)
}

/// Fold per-event results into the hypotheses store; returns
/// `(proposed, verified)`.
fn merge_hypotheses(
    store: &Store,
    events: &[Event],
    mut per_event: BTreeMap<u64, EventHypotheses>,
    stamp: &str,
) -> Result<(usize, usize), String> {
    let existing = store.load_hypotheses().map_err(|error| error.to_string())?;
    let mut merged = existing;
    let mut proposed = 0usize;
    let mut verified = 0usize;
    for event in events {
        let event_hash = cluster::event_hash(event);
        for (key, hypothesis) in per_event.remove(&event_hash).unwrap_or_default() {
            proposed += 1;
            if hypothesis.status == HypothesisStatus::Verified {
                verified += 1;
            }
            merged.insert(key, hypothesis);
        }
    }
    store
        .save(HYPOTHESES_KIND, &merged, stamp)
        .map_err(|error| error.to_string())?;
    Ok((proposed, verified))
}

/// Hypothesize + verify + gate every event, concurrently bounded by a
/// semaphore (WORK-PROGRAM #50); results keyed by event hash for a
/// deterministic fold (WORK-PROGRAM #49 discipline). Events with a
/// fresh checkpoint are reused; each completed event is checkpointed
/// immediately (WORK-PROGRAM #99).
async fn analyze_events(
    events: &[Event],
    by_id: &ItemIndex,
    progress: &mut BTreeMap<String, AnalyzeCheckpoint>,
    ctx: &AnalyzeContext,
) -> Result<(BTreeMap<u64, EventHypotheses>, usize), String> {
    let semaphore = Arc::new(tokio::sync::Semaphore::new(4));
    let mut jobs = tokio::task::JoinSet::new();
    let mut per_event: BTreeMap<u64, EventHypotheses> = BTreeMap::new();
    let mut reused = 0usize;

    for event in events {
        let event_hash = cluster::event_hash(event);
        let event_key = key_for(event_hash);
        let members = cluster::members_of(event, by_id);
        let fingerprint = event_fingerprint(event, &members);
        if is_fresh(progress.get(&event_key), fingerprint) {
            if let Some(entry) = progress.get(&event_key) {
                per_event.insert(event_hash, entry.hypotheses.clone());
                reused += 1;
                continue;
            }
        }
        let job = ctx.jobs.clone();
        let event = event.clone();
        let permit = Arc::clone(&semaphore);
        jobs.spawn(async move {
            let _permit = permit.acquire_owned().await;
            analyze_one(event, members, event_hash, fingerprint, &job).await
        });
    }

    let mut llm_error: Option<String> = None;
    while let Some(joined) = jobs.join_next().await {
        match joined {
            Ok(Ok(Some((hash, fingerprint, pairs)))) => {
                progress.insert(
                    key_for(hash),
                    AnalyzeCheckpoint {
                        fingerprint,
                        hypotheses: pairs.clone(),
                    },
                );
                ctx.store
                    .save(ANALYZE_PROGRESS_KIND, progress, &ctx.stamp)
                    .map_err(|error| error.to_string())?;
                per_event.entry(hash).or_default().extend(pairs);
            }
            Ok(Ok(None)) => {}
            Ok(Err(error)) => llm_error = Some(error),
            Err(join_error) => llm_error = Some(format!("analyze task: {join_error}")),
        }
    }
    llm_error.map_or(Ok((per_event, reused)), Err)
}

/// One event's analyze job: budget reservation, hypothesize, verify,
/// gate. `Ok(None)` means the call budget denied the request.
async fn analyze_one(
    event: Event,
    members: Vec<RawItem>,
    event_hash: u64,
    fingerprint: u64,
    job: &JobContext,
) -> Result<EventJobOutcome, String> {
    {
        let mut state = job
            .budget
            .lock()
            .map_err(|_| "budget lock poisoned".to_owned())?;
        if state.reserve_call().is_err() {
            job.exhausted.store(true, Ordering::Relaxed);
            return Ok(None);
        }
    }
    let context = HypothesisContext {
        event: event.clone(),
        items: members.clone(),
        today: job.today,
    };
    let (drafts, usage) = job
        .hypothesizer
        .hypothesize_metered(&context)
        .await
        .map_err(|e| e.to_string())?;
    {
        let mut state = job
            .budget
            .lock()
            .map_err(|_| "budget lock poisoned".to_owned())?;
        state.record(usage);
    }
    let mut out = Vec::new();
    for draft in drafts {
        let mut hypothesis = hypothesize::draft_to_hypothesis(
            &event,
            &draft,
            &members,
            job.today,
            hypothesize::DEFAULT_EXPIRY_DAYS,
        );
        cross_verify(
            &mut hypothesis,
            job.fetcher.as_ref(),
            &job.ch_auth,
            &job.verify_config,
            job.today,
        )
        .await;
        gate(&mut hypothesis);
        let key = key_for(hypothesize::hypothesis_id_hash(
            event_hash,
            &draft.statement,
        ));
        out.push((key, hypothesis));
    }
    Ok(Some((event_hash, fingerprint, out)))
}

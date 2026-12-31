//! Library wrapper for the `eventgap` binary: every subcommand's
//! logic lives here (testable, coverage-counted); `main.rs` is a
//! thin clap shell.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eventgap_analyze::cluster::{self, ClusterConfig};
use eventgap_analyze::gate::gate;
use eventgap_analyze::hypothesize::{
    self, FakeHypothesizer, HypothesisContext, Hypothesizer, RelayHypothesizer,
};
use eventgap_analyze::verify::{cross_verify, VerifyConfig};
use eventgap_core::date::{now_parts, parse_rfc3339, to_rfc3339_utc};
use eventgap_core::model::{
    key_for, Hypothesis, HypothesisStatus, Map, Outcome, RawItem, Scored, Verdict,
};
use eventgap_core::store::{merge_items, Store};
use eventgap_notify::Telegram;
use eventgap_rank::rank;
use eventgap_scrape::config::IngestConfig;
use eventgap_scrape::run::scrape_all;
use eventgap_scrape::transport::{FetchKitFetcher, Fetcher};

/// Default state dir: `$HOME/.local/share/eventgap` (or `./eventgap-state`).
#[must_use]
pub fn default_state_dir() -> PathBuf {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() => Path::new(&home).join(".local/share/eventgap"),
        _ => PathBuf::from("./eventgap-state"),
    }
}

/// Read the first non-empty trimmed line of a file.
fn read_key_file(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("key file {}: {error}", path.display()))?;
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("key file {} is empty", path.display()))
}

/// Companies House basic-auth value: `COMPANIES_HOUSE_API_KEY` env or
/// the reggap-convention key file; empty string when unconfigured.
fn ch_auth_value() -> String {
    if let Ok(key) = std::env::var("COMPANIES_HOUSE_API_KEY") {
        if !key.trim().is_empty() {
            return eventgap_scrape::ch_diff::auth_header(key.trim());
        }
    }
    Path::new(&std::env::var("HOME").unwrap_or_default())
        .join(".config/opencode/keys/ch-api-key")
        .pipe(|path| read_key_file(&path).map(|key| eventgap_scrape::ch_diff::auth_header(&key)))
        .unwrap_or_default()
}

/// Helper: apply a fallible closure to a value (avoids deep nesting).
trait Pipe: Sized {
    /// Apply `f` to `self`.
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl<T> Pipe for T {}

/// Resolve the hypothesizer seam. `--fake` wins; otherwise relay
/// envs (`EVENTGAP_LLM_BASE_URL`, `EVENTGAP_LLM_API_KEY` or key file
/// `~/.config/opencode/keys/provider-relay-key`, `EVENTGAP_LLM_MODEL`).
fn resolve_hypothesizer(
    fake: bool,
    key_file: Option<&Path>,
    fetcher: Arc<dyn Fetcher>,
) -> Result<Arc<dyn Hypothesizer>, String> {
    if fake {
        return Ok(Arc::new(FakeHypothesizer::default()));
    }
    let base_url = std::env::var("EVENTGAP_LLM_BASE_URL")
        .map_err(|_| "analyze without --fake needs EVENTGAP_LLM_BASE_URL (or --fake)".to_owned())?;
    let model = std::env::var("EVENTGAP_LLM_MODEL")
        .map_err(|_| "analyze without --fake needs EVENTGAP_LLM_MODEL (or --fake)".to_owned())?;
    let api_key = match std::env::var("EVENTGAP_LLM_API_KEY") {
        Ok(key) if !key.trim().is_empty() => key.trim().to_owned(),
        _ => {
            if let Some(path) = key_file {
                read_key_file(path)?
            } else {
                let default = Path::new(&std::env::var("HOME").unwrap_or_default())
                    .join(".config/opencode/keys/provider-relay-key");
                read_key_file(&default).map_err(|error| {
                    format!("{error}; set EVENTGAP_LLM_API_KEY or pass --llm-key-file")
                })?
            }
        }
    };
    Ok(Arc::new(RelayHypothesizer {
        base_url,
        api_key,
        model,
        fetcher,
    }))
}

/// Resolve `--now` override or wall clock → `(days, rfc3339)`.
fn resolve_now(now_override: Option<&str>) -> Result<(i64, String), String> {
    if let Some(text) = now_override {
        let ts = parse_rfc3339(text)
            .ok_or_else(|| format!("--now '{text}' is not a parsable RFC 3339 stamp"))?;
        return Ok((ts.days, to_rfc3339_utc(ts.days, ts.secs)));
    }
    let (days, secs) = now_parts();
    Ok((days, to_rfc3339_utc(days, secs)))
}

/// Ingest every enabled lane (REQ-EVG-005). Prints a lane summary.
///
/// # Errors
///
/// Config or key-file failures (string messages for the CLI).
pub async fn run_scrape(
    config_path: &Path,
    state_dir: &Path,
    now_override: Option<&str>,
) -> Result<String, String> {
    // WORK-PROGRAM #103: capacity preflight before any write.
    if !capacity_ok(state_dir)? {
        return Err(
            "scrape: <100MiB free on the state filesystem — free space and retry".to_owned(),
        );
    }
    let config_text =
        std::fs::read_to_string(config_path).map_err(|error| format!("config: {error}"))?;
    let config = IngestConfig::parse(&config_text).map_err(|error| error.to_string())?;
    let (today, stamp) = resolve_now(now_override)?;
    // WORK-PROGRAM #100: loud backwards-clock detection.
    let clock_note = clock_guard(state_dir, today)?;
    let fetcher: Arc<dyn Fetcher> = Arc::new(FetchKitFetcher::new());
    let mut outcome = scrape_all(
        &config,
        Arc::clone(&fetcher),
        today,
        &stamp,
        &ch_auth_value(),
    )
    .await;
    let store = Store::new(state_dir);
    let existing = store.load_items().map_err(|error| error.to_string())?;
    let items = std::mem::take(&mut outcome.items);
    let (merged, fresh) = merge_items(existing, items);
    outcome.manifest.total_new = fresh;
    outcome.manifest.total_items = merged.len();
    store
        .save(eventgap_core::store::ITEMS_KIND, &merged, &stamp)
        .map_err(|error| error.to_string())?;
    let runs_dir = state_dir.join("runs");
    std::fs::create_dir_all(&runs_dir).map_err(|error| format!("runs dir: {error}"))?;
    let manifest_name = stamp.replace([':', '-'], "");
    estate_data_kit::save_with_stamp(
        &runs_dir.join(format!("{manifest_name}.manifest.json")),
        eventgap_core::store::MANIFEST_KIND,
        &outcome.manifest,
        &stamp,
    )
    .map_err(|error| error.to_string())?;
    let suffix = clock_note.map_or(String::new(), |note| format!(" ⚠ {note}"));
    Ok(format!(
        "scrape: {} lanes ran, {} items parsed, {fresh} new, {} total{suffix}",
        outcome.manifest.sources.len(),
        outcome.items.len(),
        merged.len(),
    ))
}

/// Cluster + hypothesize + verify + gate (REQ-EVG-003/004/007).
///
/// # Errors
///
/// Config, key, or LLM-seam failures.
pub async fn run_analyze(
    config_path: &Path,
    state_dir: &Path,
    now_override: Option<&str>,
    fake: bool,
    llm_key_file: Option<&Path>,
) -> Result<String, String> {
    let (today, stamp) = resolve_now(now_override)?;
    let store = Store::new(state_dir);
    let items = store.load_items().map_err(|error| error.to_string())?;
    if items.is_empty() {
        return Ok("analyze: item store empty — run scrape first".to_owned());
    }
    // WORK-PROGRAM #47: one id-keyed map instead of per-event scans.
    let by_id: std::collections::BTreeMap<eventgap_core::model::ItemId, RawItem> = items
        .values()
        .cloned()
        .map(|item| (item.id, item))
        .collect();
    let item_vec: Vec<RawItem> = items.values().cloned().collect();
    let events = cluster::cluster(&item_vec, &ClusterConfig::default());
    let event_map = cluster::events_to_map(events.clone());
    store
        .save(eventgap_core::store::EVENTS_KIND, &event_map, &stamp)
        .map_err(|error| error.to_string())?;

    let fetcher: Arc<dyn Fetcher> = Arc::new(FetchKitFetcher::new());
    let hypothesizer: Arc<dyn Hypothesizer> =
        resolve_hypothesizer(fake, llm_key_file, Arc::clone(&fetcher))?;

    let config_text = std::fs::read_to_string(config_path).unwrap_or_default();
    let config = IngestConfig::parse(&config_text).unwrap_or_default();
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

    // WORK-PROGRAM #50: events are hypothesized concurrently, bounded
    // by a semaphore; results fold in event order (deterministic).
    let mut per_event = analyze_events(
        &events,
        &by_id,
        hypothesizer,
        Arc::clone(&fetcher),
        verify_config,
        ch_auth,
        today,
    )
    .await?;

    let existing = store.load_hypotheses().map_err(|error| error.to_string())?;
    let mut merged = existing;
    let mut proposed = 0usize;
    let mut verified = 0usize;
    for event in &events {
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
        .save(eventgap_core::store::HYPOTHESES_KIND, &merged, &stamp)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "analyze: {} events, {proposed} hypotheses proposed, {verified} verified",
        events.len(),
    ))
}

/// Hypothesize + verify + gate every event, concurrently bounded by a
/// semaphore (WORK-PROGRAM #50); results keyed by event hash for a
/// deterministic fold (WORK-PROGRAM #49 discipline).
async fn analyze_events(
    events: &[eventgap_core::model::Event],
    by_id: &std::collections::BTreeMap<eventgap_core::model::ItemId, RawItem>,
    hypothesizer: Arc<dyn Hypothesizer>,
    fetcher: Arc<dyn Fetcher>,
    verify_config: VerifyConfig,
    ch_auth: String,
    today: i64,
) -> Result<std::collections::BTreeMap<u64, Vec<(String, Hypothesis)>>, String> {
    let semaphore = Arc::new(tokio::sync::Semaphore::new(4));
    let mut jobs = tokio::task::JoinSet::new();
    for event in events {
        let event = event.clone();
        let members = cluster::members_of(&event, by_id);
        let hypothesizer = Arc::clone(&hypothesizer);
        let fetcher = Arc::clone(&fetcher);
        let ch_auth = ch_auth.clone();
        let permit = Arc::clone(&semaphore);
        jobs.spawn(async move {
            let _permit = permit.acquire_owned().await;
            let event_hash = cluster::event_hash(&event);
            let context = HypothesisContext {
                event: event.clone(),
                items: members.clone(),
                today,
            };
            let drafts = hypothesizer
                .hypothesize(&context)
                .await
                .map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            for draft in drafts {
                let mut hypothesis = hypothesize::draft_to_hypothesis(
                    &event,
                    &draft,
                    &members,
                    today,
                    hypothesize::DEFAULT_EXPIRY_DAYS,
                );
                cross_verify(
                    &mut hypothesis,
                    fetcher.as_ref(),
                    &ch_auth,
                    &verify_config,
                    today,
                )
                .await;
                gate(&mut hypothesis);
                let key = key_for(hypothesize::hypothesis_id_hash(
                    event_hash,
                    &draft.statement,
                ));
                out.push((event_hash, key, hypothesis));
            }
            Ok::<Vec<(u64, String, Hypothesis)>, String>(out)
        });
    }
    let mut per_event: std::collections::BTreeMap<u64, Vec<(String, Hypothesis)>> =
        std::collections::BTreeMap::new();
    let mut llm_error: Option<String> = None;
    while let Some(joined) = jobs.join_next().await {
        match joined {
            Ok(Ok(pairs)) => {
                for (hash, key, hypothesis) in pairs {
                    per_event.entry(hash).or_default().push((key, hypothesis));
                }
            }
            Ok(Err(error)) => llm_error = Some(error),
            Err(join_error) => llm_error = Some(format!("analyze task: {join_error}")),
        }
    }
    llm_error.map_or(Ok(per_event), Err)
}

/// Rank verified hypotheses (REQ-EVG-008) and persist the scores.
///
/// # Errors
///
/// Store or profile failures.
pub fn run_rank(
    state_dir: &Path,
    profile_path: Option<&Path>,
    top: usize,
) -> Result<String, String> {
    let store = Store::new(state_dir);
    let hypotheses = store.load_hypotheses().map_err(|error| error.to_string())?;
    let events = store.load_events().map_err(|error| error.to_string())?;
    let (today, stamp) = resolve_now(None)?;
    let profile_text = match profile_path {
        Some(path) => std::fs::read_to_string(path).map_err(|error| format!("profile: {error}"))?,
        None => {
            "[weights]\nnovelty = 0.35\nevidence = 0.30\naddressability = 0.20\nfreshness = 0.15\n"
                .to_owned()
        }
    };
    let profile = eventgap_rank::RankProfile::parse_profile(&profile_text)
        .map_err(|error| error.to_string())?;

    let mut sic_counts: BTreeMap<String, usize> = BTreeMap::new();
    for hypothesis in hypotheses.values() {
        for sic in &hypothesis.sic_codes {
            *sic_counts.entry(sic.clone()).or_insert(0) += 1;
        }
    }
    // WORK-PROGRAM #47: event sizes prebuilt once (no per-hypothesis scan).
    let event_sizes: std::collections::BTreeMap<eventgap_core::model::EventId, usize> = events
        .values()
        .map(|event| (event.id, event.item_ids.len()))
        .collect();
    let ranked = rank(
        &hypotheses.values().cloned().collect::<Vec<_>>(),
        |hypothesis| {
            let event_size = event_sizes.get(&hypothesis.event_id).copied().unwrap_or(1);
            eventgap_rank::ScoreContext {
                event_size,
                sic_counts: sic_counts.clone(),
                today,
            }
        },
        &profile.weights,
        false,
    );
    let mut scored_map: Map<Scored> = Map::new();
    let mut lines = Vec::new();
    for scored in ranked.iter().take(top.max(1)) {
        let key = hypotheses
            .iter()
            .find(|(_, hypothesis)| hypothesis.id == scored.hypothesis_id)
            .map(|(key, _)| key.clone())
            .unwrap_or_default();
        scored_map.insert(key.clone(), scored.clone());
        let matched = hypotheses.values().find(|h| h.id == scored.hypothesis_id);
        let statement = matched.map_or("-", |h| h.statement.as_str());
        let short: String = key.chars().take(12).collect();
        lines.push(format!("{:>5.2}  {short}  {statement}", scored.total));
    }
    store
        .save(eventgap_core::store::SCORED_KIND, &scored_map, &stamp)
        .map_err(|error| error.to_string())?;
    if lines.is_empty() {
        return Ok("rank: nothing verified to rank yet".to_owned());
    }
    Ok(format!("rank: top {}\n{}", lines.len(), lines.join("\n")))
}

/// Render (and optionally send) the digest (REQ-EVG-009).
///
/// # Errors
///
/// Store or key-file failures.
pub async fn run_digest(state_dir: &Path, top: usize, send: bool) -> Result<String, String> {
    let store = Store::new(state_dir);
    let scored = store.load_scored().map_err(|error| error.to_string())?;
    let hypotheses = store.load_hypotheses().map_err(|error| error.to_string())?;
    if scored.is_empty() {
        return Ok("digest: no ranked opportunities — run rank first".to_owned());
    }
    let (today, _stamp) = resolve_now(None)?;
    let mut entries: Vec<(String, &Scored, &Hypothesis)> = scored
        .iter()
        .filter_map(|(key, score)| {
            hypotheses
                .get(key)
                .map(|hypothesis| (key.clone(), score, hypothesis))
        })
        .collect();
    entries.sort_by(|a, b| {
        b.1.total
            .partial_cmp(&a.1.total)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let render_entries: Vec<(String, Hypothesis, Scored)> = entries
        .into_iter()
        .take(top.max(1))
        .map(|(key, score, hypothesis)| (key, hypothesis.clone(), score.clone()))
        .collect();
    let text = eventgap_notify::render_digest(&render_entries, today);
    if send {
        // WORK-PROGRAM #97: idempotent sends keyed to today's stamp —
        // a crash-retry never double-sends the same digest.
        let send_key = format!("digest-{today}");
        let sends: Map<String> = store
            .load(eventgap_core::store::SENDS_KIND)
            .map_err(|error| error.to_string())?;
        if sends.contains_key(&send_key) {
            return Ok(format!(
                "digest: already sent today ({} entries) — skipped",
                render_entries.len()
            ));
        }
        let home_var = std::env::var("HOME").unwrap_or_default();
        let home = Path::new(&home_var);
        let token = read_key_file(&home.join(".config/opencode/keys/telegram-clawdius-bot"))?;
        let chat = read_key_file(&home.join(".config/opencode/keys/telegram-chat"))?;
        Telegram::new(token, chat).send(&text).await;
        let mut sends = sends;
        sends.insert(send_key, format!("{} entries", render_entries.len()));
        store
            .save(
                eventgap_core::store::SENDS_KIND,
                &sends,
                &stamp_today(today),
            )
            .map_err(|error| error.to_string())?;
        return Ok(format!("digest: sent ({} entries)", render_entries.len()));
    }
    Ok(text)
}

/// RFC 3339 for a day number at midnight (store stamp helper).
fn stamp_today(days: i64) -> String {
    eventgap_core::date::to_rfc3339_utc(days, 0)
}

/// Record outcomes from a review file (REQ-EVG-010) — the eval
/// corpus. Input: `{"reviews":[{"id":"<store key>","verdict":"hit|miss","notes":"…"}]}`.
///
/// # Errors
///
/// Store or input failures; unknown keys are reported in the output.
pub fn run_outcome(state_dir: &Path, review_path: &Path) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct ReviewFile {
        reviews: Vec<ReviewEntry>,
    }
    #[derive(serde::Deserialize)]
    struct ReviewEntry {
        id: String,
        verdict: String,
        #[serde(default)]
        notes: String,
    }
    let text = std::fs::read_to_string(review_path).map_err(|error| format!("review: {error}"))?;
    let file: ReviewFile =
        serde_json::from_str(&text).map_err(|error| format!("review json: {error}"))?;
    let store = Store::new(state_dir);
    let mut hypotheses = store.load_hypotheses().map_err(|error| error.to_string())?;
    let mut outcomes = store.load_outcomes().map_err(|error| error.to_string())?;
    let (today, stamp) = resolve_now(None)?;
    let mut applied = 0usize;
    let mut unknown = 0usize;
    for entry in &file.reviews {
        let Some(matched) = hypotheses.get_mut(&entry.id) else {
            unknown += 1;
            continue;
        };
        let verdict = match entry.verdict.as_str() {
            "hit" => Verdict::Hit,
            "miss" => Verdict::Miss,
            other => return Err(format!("verdict '{other}' is not hit|miss")),
        };
        matched.status = match verdict {
            Verdict::Hit => HypothesisStatus::Hit,
            Verdict::Miss => HypothesisStatus::Miss,
        };
        outcomes.insert(
            entry.id.clone(),
            Outcome {
                hypothesis_id: matched.id,
                verdict,
                reviewed_day: today,
                notes: entry.notes.clone(),
            },
        );
        applied += 1;
    }
    store
        .save(eventgap_core::store::HYPOTHESES_KIND, &hypotheses, &stamp)
        .map_err(|error| error.to_string())?;
    store
        .save(eventgap_core::store::OUTCOMES_KIND, &outcomes, &stamp)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "outcome: {} applied, {} unknown keys ({} total outcomes)",
        applied,
        unknown,
        outcomes.len(),
    ))
}

/// List hypotheses whose expiry passed without an outcome — the
/// review queue (REQ-EVG-010).
///
/// # Errors
///
/// Store failures.
pub fn run_review_queue(state_dir: &Path) -> Result<String, String> {
    let store = Store::new(state_dir);
    let hypotheses = store.load_hypotheses().map_err(|error| error.to_string())?;
    let outcomes = store.load_outcomes().map_err(|error| error.to_string())?;
    let (today, _stamp) = resolve_now(None)?;
    let due: Vec<(String, &Hypothesis)> = hypotheses
        .iter()
        .filter(|(key, hypothesis)| {
            hypothesis.expires_day < today
                && !outcomes.contains_key(*key)
                && matches!(
                    hypothesis.status,
                    HypothesisStatus::Verified
                        | HypothesisStatus::Draft
                        | HypothesisStatus::Expired
                )
        })
        .map(|(key, hypothesis)| (key.clone(), hypothesis))
        .collect();
    if due.is_empty() {
        return Ok("review: queue empty".to_owned());
    }
    let lines: Vec<String> = due
        .iter()
        .map(|(key, hypothesis)| {
            let short: String = key.chars().take(12).collect();
            format!(
                "{short}  {} (expired {})",
                hypothesis.statement, hypothesis.expires_day,
            )
        })
        .collect();
    Ok(format!("review: {} due\n{}", lines.len(), lines.join("\n")))
}

/// Capacity preflight (WORK-PROGRAM #103): refuse runs when the
/// state filesystem has < 100 MiB free (measured via `df -k`;
/// std has no statvfs).
fn capacity_ok(path: &Path) -> Result<bool, String> {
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
fn clock_guard(state_dir: &Path, today: i64) -> Result<Option<String>, String> {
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

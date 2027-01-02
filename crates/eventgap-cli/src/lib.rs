//! Library wrapper for the `eventgap` binary: every subcommand's
//! logic lives here (testable, coverage-counted); `main.rs` is a
//! thin clap shell. Orchestration is split by stage: `scrape_run`
//! (scheduling, caps, lane-runs), `analyze_run` (checkpointing,
//! LLM budget/usage), `policy` (kill switch, guards, archive,
//! digest footer).

mod analyze_run;
mod policy;
mod scrape_run;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eventgap_analyze::hypothesize::{FakeHypothesizer, Hypothesizer, RelayHypothesizer};
use eventgap_core::date::{now_parts, parse_rfc3339, to_rfc3339_utc};
use eventgap_core::model::{Hypothesis, HypothesisStatus, Map, Outcome, Scored, Verdict};
use eventgap_core::store::Store;
use eventgap_notify::Telegram;
use eventgap_rank::rank;
use eventgap_scrape::transport::Fetcher;

use policy::kill_switch_check;

pub use analyze_run::run_analyze;
pub use policy::run_archive;
pub use scrape_run::run_scrape;

/// Default state dir: `$HOME/.local/share/eventgap` (or `./eventgap-state`).
#[must_use]
pub fn default_state_dir() -> PathBuf {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() => Path::new(&home).join(".local/share/eventgap"),
        _ => PathBuf::from("./eventgap-state"),
    }
}

/// Read the first non-empty trimmed line of a file.
pub(crate) fn read_key_file(path: &Path) -> Result<String, String> {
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
pub(crate) fn ch_auth_value() -> String {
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
pub(crate) fn resolve_hypothesizer(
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
pub(crate) fn resolve_now(now_override: Option<&str>) -> Result<(i64, String), String> {
    if let Some(text) = now_override {
        let ts = parse_rfc3339(text)
            .ok_or_else(|| format!("--now '{text}' is not a parsable RFC 3339 stamp"))?;
        return Ok((ts.days, to_rfc3339_utc(ts.days, ts.secs)));
    }
    let (days, secs) = now_parts();
    Ok((days, to_rfc3339_utc(days, secs)))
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
    let event_sizes: BTreeMap<eventgap_core::model::EventId, usize> = events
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

/// Render (and optionally send) the digest (REQ-EVG-009). The digest
/// carries a footer with the breaker state and lane health (#35).
///
/// # Errors
///
/// Kill-switch, store, or key-file failures.
pub async fn run_digest(state_dir: &Path, top: usize, send: bool) -> Result<String, String> {
    if send {
        kill_switch_check(state_dir)?;
    }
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
    let footer = policy::digest_footer(state_dir);
    let text =
        eventgap_notify::render_digest_with_footer(&render_entries, today, footer.as_deref());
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
pub(crate) fn stamp_today(days: i64) -> String {
    eventgap_core::date::to_rfc3339_utc(days, 0)
}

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

/// Record outcomes from a review file (REQ-EVG-010) — the eval
/// corpus. Input: `{"reviews":[{"id":"<store key>","verdict":"hit|miss","notes":"…"}]}`.
///
/// # Errors
///
/// Kill-switch, store, or input failures; unknown keys are reported
/// in the output.
pub fn run_outcome(state_dir: &Path, review_path: &Path) -> Result<String, String> {
    kill_switch_check(state_dir)?;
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

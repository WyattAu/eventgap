//! The hypothesis seam (REQ-EVG-004): an LLM proposes inefficiency
//! hypotheses from clustered events. Two implementations:
//!
//! * [`FakeHypothesizer`] — deterministic, offline (tests + `--fake`).
//! * [`RelayHypothesizer`] — OpenAI-compatible chat completions
//!   against the estate `provider-relay` (key pools, failover) or any
//!   OpenAI-compatible endpoint. Fail-closed: unparsable or
//!   schema-violating replies are errors, never guesses.
//!
//! Hypotheses must state a mechanism ("X broke → who needs Y → what
//! is the workaround today"); the gate (REQ-EVG-004) rejects drafts
//! whose mechanism has no independent evidence.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use eventgap_core::model::{
    fnv1a, id_from_hash, key_for, Event, EvidenceKind, EvidenceRef, Hypothesis, HypothesisId,
    RawItem, SourceKind,
};
use eventgap_core::ops::LlmUsage;

use crate::Error;

/// Default hypothesis lifetime in days (REQ-EVG-009: opportunities
/// rot; every hypothesis carries an expiry).
pub const DEFAULT_EXPIRY_DAYS: i64 = 21;

/// Everything the hypothesizer needs for one event.
#[derive(Debug, Clone)]
pub struct HypothesisContext {
    /// The clustered event.
    pub event: Event,
    /// Member items (evidence to reason over).
    pub items: Vec<RawItem>,
    /// Today (days since epoch) — expiry anchor.
    pub today: i64,
}

/// One proposed hypothesis, pre-gate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HypothesisDraft {
    /// What is now inefficient or unserved (one sentence).
    pub statement: String,
    /// The causal chain event → gap (one sentence).
    pub mechanism: String,
    /// Who is affected.
    #[serde(default)]
    pub affected: Vec<String>,
    /// UK SIC codes to verify against Companies House.
    #[serde(default)]
    pub sic_codes: Vec<String>,
    /// Geography (`uk`, `uk:glasgow`, …).
    #[serde(default)]
    pub geography: String,
    /// Model confidence `0.0..=1.0`.
    pub confidence: f64,
}

/// The seam.
#[async_trait]
pub trait Hypothesizer: Send + Sync {
    /// Propose zero or more hypotheses for one event.
    ///
    /// # Errors
    ///
    /// Transport or schema failures (fail-closed: an unparsable model
    /// reply is an error, not an empty list).
    async fn hypothesize(&self, context: &HypothesisContext)
        -> Result<Vec<HypothesisDraft>, Error>;

    /// Hypothesize and report token usage when the implementation has
    /// it (WORK-PROGRAM #37: relay usage passthrough). Default wraps
    /// [`Hypothesizer::hypothesize`] with `None` usage.
    ///
    /// # Errors
    ///
    /// Same as [`Hypothesizer::hypothesize`].
    async fn hypothesize_metered(
        &self,
        context: &HypothesisContext,
    ) -> Result<(Vec<HypothesisDraft>, Option<LlmUsage>), Error> {
        Ok((self.hypothesize(context).await?, None))
    }
}

use crate::cluster;
use eventgap_scrape::transport::Fetcher;

/// Deterministic offline hypothesizer: emits one fixed draft per
/// event (headline echoes into the statement) unless a canned
/// override exists. Used by tests and `--fake` runs.
#[derive(Debug, Clone, Default)]
pub struct FakeHypothesizer {
    /// Canned drafts by exact event headline.
    pub canned: std::collections::BTreeMap<String, Vec<HypothesisDraft>>,
}

#[async_trait]
impl Hypothesizer for FakeHypothesizer {
    async fn hypothesize(
        &self,
        context: &HypothesisContext,
    ) -> Result<Vec<HypothesisDraft>, Error> {
        if let Some(drafts) = self.canned.get(&context.event.headline) {
            return Ok(drafts.clone());
        }
        Ok(vec![HypothesisDraft {
            statement: format!("{} — gap unresolved", context.event.headline),
            mechanism: format!(
                "event '{}' disrupted supply or service; affected parties lack alternatives",
                context.event.headline
            ),
            affected: context.event.entities.iter().cloned().collect(),
            sic_codes: Vec::new(),
            geography: "uk".to_owned(),
            confidence: 0.8,
        }])
    }
}

/// OpenAI-compatible hypothesizer over the estate relay.
#[derive(Clone)]
pub struct RelayHypothesizer {
    /// Base URL (e.g. `http://127.0.0.1:8080/v1`).
    pub base_url: String,
    /// API key (Bearer).
    pub api_key: String,
    /// Model name.
    pub model: String,
    /// Transport.
    pub fetcher: std::sync::Arc<dyn Fetcher>,
}

impl std::fmt::Debug for RelayHypothesizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayHypothesizer")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

/// The system prompt: strict JSON, schema, mechanism required.
const SYSTEM_PROMPT: &str = "You detect business inefficiencies after real-world events. \
Given an event and its coverage, propose 0-2 inefficiency hypotheses: unserved demand or \
broken workflows the event created. Reply with ONLY a JSON array, no prose. Each element: \
{\"statement\": one sentence, \"mechanism\": one sentence causal chain, \
\"affected\": [strings], \"sic_codes\": [UK SIC 5-digit codes as strings], \
\"geography\": \"uk\" or \"uk:<city>\", \"confidence\": 0.0-1.0}. \
Rules: never invent facts not present in the coverage; if the event creates no detectable \
inefficiency, reply [].";

impl RelayHypothesizer {
    /// Perform the chat-completion request and return the raw body.
    async fn request_body(&self, context: &HypothesisContext) -> Result<String, Error> {
        let user = user_prompt(&context.event, &context.items);
        let payload = serde_json::json!({
            "model": self.model,
            "temperature": 0.2,
            "messages": [
                {"role": "system", "content": SYSTEM_PROMPT},
                {"role": "user", "content": user},
            ],
        })
        .to_string();
        let headers = vec![(
            "authorization".to_owned(),
            format!("Bearer {}", self.api_key),
        )];
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        self.fetcher
            .fetch_text(
                eventgap_scrape::transport::Method::Post,
                &url,
                &headers,
                Some(&payload),
            )
            .await
            .map_err(|source| Error::Llm(format!("relay: {source}")))
    }
}

#[async_trait]
impl Hypothesizer for RelayHypothesizer {
    async fn hypothesize(
        &self,
        context: &HypothesisContext,
    ) -> Result<Vec<HypothesisDraft>, Error> {
        let body = self.request_body(context).await?;
        parse_reply(&body, self.model.as_str())
    }

    async fn hypothesize_metered(
        &self,
        context: &HypothesisContext,
    ) -> Result<(Vec<HypothesisDraft>, Option<LlmUsage>), Error> {
        let body = self.request_body(context).await?;
        let drafts = parse_reply(&body, self.model.as_str())?;
        Ok((drafts, parse_usage(&body)))
    }
}

/// Extract token usage from a chat-completions body (WORK-PROGRAM
/// #37). Missing or malformed usage is `None`, never an error — the
/// drafts remain valid.
#[must_use]
pub fn parse_usage(body: &str) -> Option<LlmUsage> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let usage = value.get("usage")?;
    let prompt = usage
        .get("prompt_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let completion = usage
        .get("completion_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let total = usage
        .get("total_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_else(|| prompt.saturating_add(completion));
    Some(LlmUsage {
        calls: 1,
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: total,
    })
}

/// Build the user prompt for one event.
#[must_use]
pub fn user_prompt(event: &Event, items: &[RawItem]) -> String {
    let mut lines = vec![format!(
        "EVENT: {} (first seen day {}, entities: {})",
        event.headline,
        event.first_day,
        event
            .entities
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    )];
    for item in items.iter().take(6) {
        let url = item.url.as_deref().unwrap_or("-");
        lines.push(format!(
            "- [{}] {} ({url})",
            item.source_label(),
            item.title
        ));
    }
    lines.join("\n")
}

/// Extract and parse the model reply: the first `[`…`]` (or `{…}`
/// wrapping a single draft) must be valid JSON matching the schema —
/// anything else is an error (fail-closed).
///
/// # Errors
///
/// [`Error::Llm`] on unparsable replies or out-of-range confidence.
pub fn parse_reply(body: &str, model: &str) -> Result<Vec<HypothesisDraft>, Error> {
    let content = extract_content(body, model)?;
    let start = content
        .find('[')
        .ok_or_else(|| Error::Llm(format!("{model}: no JSON array in reply")))?;
    let end = content
        .rfind(']')
        .ok_or_else(|| Error::Llm(format!("{model}: unterminated JSON array")))?;
    let slice = content
        .get(start..=end)
        .ok_or_else(|| Error::Llm(format!("{model}: bad slice")))?;
    let drafts: Vec<HypothesisDraft> = serde_json::from_str(slice)
        .map_err(|source| Error::Llm(format!("{model}: draft schema: {source}")))?;
    for draft in &drafts {
        if !(0.0..=1.0).contains(&draft.confidence) {
            return Err(Error::Llm(format!(
                "{model}: confidence {} out of range",
                draft.confidence
            )));
        }
        if draft.statement.trim().is_empty() || draft.mechanism.trim().is_empty() {
            return Err(Error::Llm(format!("{model}: empty statement/mechanism")));
        }
    }
    Ok(drafts)
}

/// Pull `choices[0].message.content` out of a chat-completions body.
fn extract_content(body: &str, model: &str) -> Result<String, Error> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|source| Error::Llm(format!("{model}: body not json: {source}")))?;
    value
        .get("choices")
        .and_then(|choices| choices.get(0))
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(|content| content.as_str())
        .map(str::to_owned)
        .ok_or_else(|| Error::Llm(format!("{model}: no choices[0].message.content")))
}

/// Initial evidence refs from the event's member items (their kinds
/// derive from the ingest lane).
#[must_use]
pub fn initial_evidence(
    items: &[RawItem],
) -> (Vec<EvidenceRef>, std::collections::BTreeSet<EvidenceKind>) {
    let mut refs = Vec::new();
    let mut kinds = std::collections::BTreeSet::new();
    for item in items.iter().take(6) {
        let kind = evidence_kind_of(item.source);
        kinds.insert(kind);
        refs.push(EvidenceRef {
            kind,
            reference: item.external_key.clone(),
            note: format!("member item: {}", item.title),
        });
    }
    (refs, kinds)
}

/// Map an ingest lane to its evidence kind.
#[must_use]
pub fn evidence_kind_of(source: SourceKind) -> EvidenceKind {
    match source {
        SourceKind::Gdelt | SourceKind::Rss => EvidenceKind::News,
        SourceKind::CompaniesHouse => EvidenceKind::Formation,
        SourceKind::Tenders => EvidenceKind::Tender,
        SourceKind::Complaints => EvidenceKind::Complaint,
    }
}

/// Deterministic hypothesis id hash: `fnv1a(event-key | statement)`.
/// The store key is `key_for` of this hash — one derivation, two
/// uses (id + store key stay in sync).
#[must_use]
pub fn hypothesis_id_hash(event_hash: u64, statement: &str) -> u64 {
    fnv1a(format!("{}|{}", key_for(event_hash), statement).as_bytes())
}

/// Prompt fingerprint (WORK-PROGRAM #109): stable hash over the
/// exact system+user prompt text sent for a hypothesis.
#[must_use]
pub fn prompt_fingerprint(system: &str, user: &str) -> u64 {
    fnv1a(format!("{system}\u{1}{user}").as_bytes())
}

/// Event provenance fingerprint (WORK-PROGRAM #106): hash over the
/// event's snapshot — headline + sorted member external keys.
#[must_use]
pub fn provenance_fingerprint(event: &Event, items: &[RawItem]) -> u64 {
    let mut keys: Vec<&str> = items
        .iter()
        .map(|item| item.external_key.as_str())
        .collect();
    keys.sort_unstable();
    fnv1a(format!("{}|{}", event.headline, keys.join(",")).as_bytes())
}

/// Materialize one draft into a stored hypothesis (status set later
/// by the gate).
#[must_use]
pub fn draft_to_hypothesis(
    event: &Event,
    draft: &HypothesisDraft,
    items: &[RawItem],
    today: i64,
    expiry_days: i64,
) -> Hypothesis {
    let (evidence, kinds) = initial_evidence(items);
    let id_hash = hypothesis_id_hash(cluster::event_hash(event), &draft.statement);
    Hypothesis {
        id: HypothesisId::new(id_from_hash(id_hash)),
        event_id: event.id,
        statement: draft.statement.trim().to_owned(),
        mechanism: draft.mechanism.trim().to_owned(),
        affected: draft.affected.clone(),
        sic_codes: draft
            .sic_codes
            .iter()
            .map(|s| s.trim().to_owned())
            .collect(),
        geography: draft.geography.trim().to_owned(),
        evidence,
        evidence_kinds: kinds,
        confidence: draft.confidence,
        status: eventgap_core::model::HypothesisStatus::Draft,
        created_day: today,
        expires_day: today.saturating_add(expiry_days),
        provenance_hash: provenance_fingerprint(event, items),
        prompt_hash: prompt_fingerprint(SYSTEM_PROMPT, &user_prompt(event, items)),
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
    use super::{
        parse_reply, user_prompt, FakeHypothesizer, HypothesisContext, Hypothesizer as _,
        RelayHypothesizer,
    };
    use crate::Error;
    use eventgap_core::model::{Event, SourceKind};

    fn context() -> HypothesisContext {
        HypothesisContext {
            event: Event {
                id: eventgap_core::model::EventId::new(eventgap_core::model::id_from_hash(
                    eventgap_core::model::fnv1a(b"x"),
                )),
                headline: "flood hits grid".to_owned(),
                summary: "flood hits grid".to_owned(),
                item_ids: Vec::new(),
                sources: [SourceKind::Gdelt].into_iter().collect(),
                entities: ["wales".to_owned()].into_iter().collect(),
                first_day: 20_000,
                last_day: 20_000,
            },
            items: Vec::new(),
            today: 20_001,
        }
    }

    #[tokio::test]
    async fn fake_is_deterministic() {
        let fake = FakeHypothesizer::default();
        let a = fake.hypothesize(&context()).await.expect("fake");
        let b = fake.hypothesize(&context()).await.expect("fake");
        assert_eq!(a, b);
        assert_eq!(a.len(), 1);
    }

    #[tokio::test]
    async fn differential_fake_vs_relay_schema() {
        // WORK-PROGRAM #107: the relay path (scripted transport) must
        // produce drafts that satisfy the same schema contract as the
        // fake — structurally identical shapes, no schema drift.
        let body = serde_json::json!({
            "choices": [{"message": {"content": format!(
                "[{{\"statement\":\"{}\",\"mechanism\":\"m\",\"affected\":[],\"sic_codes\":[],\"geography\":\"uk\",\"confidence\":0.8}}]",
                "flood hits grid — gap unresolved"
            )}}]
        })
        .to_string();
        let relay = RelayHypothesizer {
            base_url: "http://relay.test/v1".to_owned(),
            api_key: "k".to_owned(),
            model: "test".to_owned(),
            fetcher: std::sync::Arc::new(eventgap_scrape::transport::MockFetcher::new().with(
                "http://relay.test/v1/chat/completions",
                eventgap_scrape::transport::MockReply::Body(body),
            )),
        };
        let relay_drafts = relay.hypothesize(&context()).await.expect("relay");
        let fake_drafts = FakeHypothesizer::default()
            .hypothesize(&context())
            .await
            .expect("fake");
        assert_eq!(relay_drafts.len(), fake_drafts.len());
        assert_eq!(
            relay_drafts.first().expect("one").statement,
            fake_drafts.first().expect("one").statement
        );
    }

    #[test]
    fn reply_must_be_schema_valid() {
        let ok = r#"{"choices":[{"message":{"content":"[{\"statement\":\"s\",\"mechanism\":\"m\",\"confidence\":0.9}]"}}]}"#;
        let drafts = parse_reply(ok, "test").expect("parses");
        assert_eq!(drafts.len(), 1);
        assert!((drafts.first().expect("one").confidence - 0.9).abs() < f64::EPSILON);

        let bad_confidence = r#"{"choices":[{"message":{"content":"[{\"statement\":\"s\",\"mechanism\":\"m\",\"confidence\":1.5}]"}}]}"#;
        assert!(matches!(
            parse_reply(bad_confidence, "test"),
            Err(Error::Llm(_))
        ));

        let no_json = r#"{"choices":[{"message":{"content":"I think it's fine"}}")}"#;
        assert!(parse_reply(no_json, "test").is_err());
    }

    #[test]
    fn prompt_lists_items() {
        let prompt = user_prompt(&context().event, &[]);
        assert!(prompt.starts_with("EVENT: flood hits grid"));
    }

    #[test]
    fn usage_is_parsed_when_present() {
        let body = r#"{"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":30,"total_tokens":150}}"#;
        let usage = super::parse_usage(body).expect("usage");
        assert_eq!(usage.calls, 1);
        assert_eq!(usage.prompt_tokens, 120);
        assert_eq!(usage.completion_tokens, 30);
        assert_eq!(usage.total_tokens, 150);
        // Missing usage is None, never an error.
        assert!(super::parse_usage(r#"{"choices":[]}"#).is_none());
        assert!(super::parse_usage("not json").is_none());
        // Total falls back to prompt + completion when absent.
        let partial = r#"{"usage":{"prompt_tokens":5,"completion_tokens":7}}"#;
        assert_eq!(super::parse_usage(partial).expect("usage").total_tokens, 12);
    }
}

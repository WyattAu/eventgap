//! The normalized domain model (REQ-EVG-001): raw items, clustered
//! events, evidence-gated hypotheses, explainable scores, outcomes.
//!
//! Everything downstream of ingest learns fields, never source shapes
//! (the opphub "normalize at ingest" principle, ADR-0002). Money is
//! not modelled here; when it appears downstream it is carried as
//! Decimal strings (estate convention).
//!
//! IDs are typed newtypes (dogfooded `typedids`) built from
//! deterministic hashes of their natural keys, so re-runs over the
//! same inputs produce identical stores (REQ-EVG-006).

use std::collections::{BTreeMap, BTreeSet};
use std::string::String;
use std::vec::Vec;

use typedids::TypedId;

/// Typed identifier for one ingested raw item.
#[derive(
    TypedId,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct ItemId(#[serde(with = "typedids::uuid::serde::hyphenated")] uuid::Uuid);

/// Typed identifier for one clustered event.
#[derive(
    TypedId,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct EventId(#[serde(with = "typedids::uuid::serde::hyphenated")] uuid::Uuid);

/// Typed identifier for one inefficiency hypothesis.
#[derive(
    TypedId,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
pub struct HypothesisId(#[serde(with = "typedids::uuid::serde::hyphenated")] uuid::Uuid);

/// Where an item came from. The ingest lane is part of identity: the
/// evidence gate (REQ-EVG-004) counts *distinct sources of evidence*,
/// not distinct documents.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// GDELT 2.0 event/article stream.
    Gdelt,
    /// RSS/Atom feeds (incl. the `FreshRSS` aggregate).
    Rss,
    /// Companies House (formations, filings).
    CompaniesHouse,
    /// Public procurement notices (Contracts Finder / Find a Tender).
    Tenders,
    /// Complaint/pain-signal lane (problem-miner findings).
    Complaints,
}

/// What kind of evidence a reference carries. The gate requires two
/// *distinct kinds* (REQ-EVG-004) — two news articles about the same
/// event are one kind.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    /// News/event coverage (GDELT, RSS).
    News,
    /// Company formations or filings (Companies House).
    Formation,
    /// A published procurement notice.
    Tender,
    /// A complaint / pain signal.
    Complaint,
}

/// One normalized ingested record. `external_key` is the per-source
/// identity (`"<source-kind>|<natural key>"`) used for idempotent
/// re-runs; `id` is the hash of that key.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RawItem {
    /// Deterministic item id.
    pub id: ItemId,
    /// Ingest lane.
    pub source: SourceKind,
    /// Title or headline (normalized text is derived, never stored).
    pub title: String,
    /// Stable per-source identity, `"<kind>|<natural key>"`.
    pub external_key: String,
    /// Canonical URL when the source declares one.
    pub url: Option<String>,
    /// Body snippet / summary (plain text).
    pub summary: String,
    /// Publish day (days since epoch) when the source declares one.
    pub published_day: Option<i64>,
    /// Publish timestamp when parseable, RFC 3339 UTC.
    pub published_rfc3339: Option<String>,
    /// Ingest day (days since epoch).
    pub fetched_day: i64,
}

impl RawItem {
    /// Short lane label for prompts and logs.
    #[must_use]
    pub fn source_label(&self) -> &'static str {
        match self.source {
            SourceKind::Gdelt => "gdelt",
            SourceKind::Rss => "rss",
            SourceKind::CompaniesHouse => "companies-house",
            SourceKind::Tenders => "tenders",
            SourceKind::Complaints => "complaints",
        }
    }
}

/// One clustered event: several items that refer to the same
/// real-world occurrence (REQ-EVG-003).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Event {
    /// Deterministic event id (hash of normalized headline + first day).
    pub id: EventId,
    /// Short headline (the cluster seed's normalized title).
    pub headline: String,
    /// One-paragraph aggregation of member summaries.
    pub summary: String,
    /// Member item ids (sorted, deduplicated).
    pub item_ids: Vec<ItemId>,
    /// Distinct member sources (the event's initial evidence kinds).
    pub sources: BTreeSet<SourceKind>,
    /// Extracted entity names (companies, places, commodities).
    pub entities: BTreeSet<String>,
    /// Earliest member publish day.
    pub first_day: i64,
    /// Most recent member publish day.
    pub last_day: i64,
}

/// Lifecycle of a hypothesis. `hit`/`miss` are set by the outcome
/// loop (REQ-EVG-010); `expired` is the pre-review parked state.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum HypothesisStatus {
    /// Proposed, insufficient evidence.
    Draft,
    /// Passed the ≥2-distinct-evidence-kinds gate.
    Verified,
    /// Rejected (low confidence or failed gate on hard evidence).
    Rejected,
    /// Past expiry without a recorded outcome.
    Expired,
    /// Outcome recorded: the opportunity was real.
    Hit,
    /// Outcome recorded: not real.
    Miss,
}

/// A pointer to one piece of evidence supporting a hypothesis.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EvidenceRef {
    /// Evidence kind.
    pub kind: EvidenceKind,
    /// Stable pointer (item external key, company number, tender id).
    pub reference: String,
    /// Why this supports the hypothesis (one line).
    pub note: String,
}

/// One proposed inefficiency tied to an event.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hypothesis {
    /// Deterministic hypothesis id.
    pub id: HypothesisId,
    /// The event that triggered the proposal.
    pub event_id: EventId,
    /// What is now inefficient or unserved (one sentence).
    pub statement: String,
    /// The causal chain event → gap (one sentence; confabulation
    /// guard: the gate rejects mechanisms with no evidence, REQ-EVG-004).
    pub mechanism: String,
    /// Who is affected (companies, sectors, places).
    pub affected: Vec<String>,
    /// UK SIC codes to verify against Companies House.
    pub sic_codes: Vec<String>,
    /// Geography (e.g. `uk`, `uk:glasgow`).
    pub geography: String,
    /// Evidence accumulated (initial items + verifier findings).
    pub evidence: Vec<EvidenceRef>,
    /// Distinct evidence kinds currently backing this hypothesis.
    pub evidence_kinds: BTreeSet<EvidenceKind>,
    /// LLM confidence `0.0..=1.0` (deterministic fakes emit fixed
    /// values; the gate thresholds it, REQ-EVG-004).
    pub confidence: f64,
    /// Lifecycle status.
    pub status: HypothesisStatus,
    /// Proposal day (days since epoch).
    pub created_day: i64,
    /// Expiry day: after this the hypothesis is stale and must be
    /// outcome-reviewed (REQ-EVG-009).
    pub expires_day: i64,
    /// Provenance fingerprint (WORK-PROGRAM #106): hash of the exact
    /// event snapshot (headline + member keys) at proposal time.
    #[serde(default)]
    pub provenance_hash: u64,
    /// Prompt fingerprint (WORK-PROGRAM #109): hash of the prompt
    /// text that produced this hypothesis — prompt regressions are
    /// bisectable.
    #[serde(default)]
    pub prompt_hash: u64,
}

/// The explainable ranking output (opphub-rank style: every factor
/// and its contribution is shown, REQ-EVG-008).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Scored {
    /// The hypothesis this score belongs to.
    pub hypothesis_id: HypothesisId,
    /// Novelty factor, `0.0..=1.0`.
    pub novelty: f64,
    /// Evidence factor, `0.0..=1.0`.
    pub evidence: f64,
    /// Addressability factor, `0.0..=1.0`.
    pub addressability: f64,
    /// Freshness factor, `0.0..=1.0`.
    pub freshness: f64,
    /// Weighted total, `0.0..=1.0`.
    pub total: f64,
    /// Ordered explanation lines (factor → contribution).
    pub explanation: Vec<String>,
}

/// Verdict recorded by the outcome loop.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The opportunity was real and actionable.
    Hit,
    /// The opportunity was not real / not actionable.
    Miss,
}

/// One recorded outcome (the eval corpus, REQ-EVG-010).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Outcome {
    /// The hypothesis reviewed.
    pub hypothesis_id: HypothesisId,
    /// Recorded verdict.
    pub verdict: Verdict,
    /// Review day (days since epoch).
    pub reviewed_day: i64,
    /// Free-text justification (feeds hypothesis-prompt evals).
    pub notes: String,
}

/// Deterministic 64-bit FNV-1a hash — the id/seed workhorse. Stable
/// across builds and platforms by construction (integer-only).
#[must_use]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Build a `uuid::Uuid` from a hash (testable, deterministic). Wrap
/// with the site's typed id (`ItemId::new(id_from_hash(..))` etc.);
/// the constant tag marks the id family, the low 64 bits the hash.
#[must_use]
pub fn id_from_hash(hash: u64) -> uuid::Uuid {
    uuid::Uuid::from_u128((0x6567_6170u128 << 96) | u128::from(hash))
}

/// Store-map key for a typed id: 32 lowercase hex chars (stable bytes).
#[must_use]
pub fn key_for(hash: u64) -> String {
    format!("{hash:032x}")
}

/// Re-export for callers that need the `BTreeMap` payload convention.
pub type Map<T> = BTreeMap<String, T>;

//! Digest rendering + Telegram delivery (REQ-EVG-009).
//!
//! `render_digest` is pure and tested; `send_digest` wraps the
//! dogfooded `alertkit` Telegram sink and is fire-and-forget — alert
//! failures must never take the pipeline down.

use std::time::{SystemTime, UNIX_EPOCH};

use feedkit::Alert;

use eventgap_core::date::{day_to_ymd, to_rfc3339_utc};
use eventgap_core::model::{Hypothesis, HypothesisStatus, Scored};
use std::fmt::Write as _;

/// Telegram delivery sink (dogfooded `alertkit`).
#[derive(Clone)]
pub struct Telegram {
    sink: alertkit::TelegramSink,
}

impl Telegram {
    /// Sink for a bot token + chat id pair.
    #[must_use]
    pub fn new(bot_token: String, chat_id: String) -> Self {
        Self {
            sink: alertkit::TelegramSink::new(bot_token, chat_id),
        }
    }

    /// Send one digest. Fire-and-forget: errors log, never return.
    pub async fn send(&self, text: &str) {
        let ts_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| {
                i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
            });
        let alert = Alert {
            rule_id: "eventgap.digest".to_owned(),
            rule_name: "eventgap".to_owned(),
            message: text.to_owned(),
            entity: "eventgap".to_owned(),
            ts_ms,
        };
        self.sink.send(&alert).await;
    }
}

/// Render the digest for top-scored hypotheses (ordered as given).
/// Each entry carries its store key so `outcome` reviews can
/// reference it. Telegram-friendly: ≤ ~3900 chars total.
#[must_use]
pub fn render_digest(entries: &[(String, Hypothesis, Scored)], generated_days: i64) -> String {
    render_digest_with_footer(entries, generated_days, None)
}

/// Render the digest plus an optional footer line (breaker state and
/// lane health, WORK-PROGRAM #35). Telegram-friendly: ≤ ~3900 chars.
#[must_use]
pub fn render_digest_with_footer(
    entries: &[(String, Hypothesis, Scored)],
    generated_days: i64,
    footer: Option<&str>,
) -> String {
    let mut out = format!(
        "eventgap · {} opportunities ({})\n",
        entries.len(),
        day_to_ymd(generated_days)
    );
    for (idx, (key, hypothesis, scored)) in entries.iter().enumerate() {
        let status_note = match hypothesis.status {
            HypothesisStatus::Verified => "verified",
            HypothesisStatus::Draft => "draft",
            _ => "other",
        };
        let _ = write!(
            out,
            "\n{}. [{:.2}] ({status_note}) {}\n",
            idx + 1,
            scored.total,
            hypothesis.statement
        );
        let _ = writeln!(out, "  mechanism: {}", hypothesis.mechanism);
        if !hypothesis.sic_codes.is_empty() {
            let _ = writeln!(out, "  sic: {}", hypothesis.sic_codes.join(", "));
        }
        let _ = writeln!(
            out,
            "  evidence: {} · expires {}",
            hypothesis.evidence_kinds.len(),
            day_to_ymd(hypothesis.expires_day)
        );
        let _ = writeln!(out, "  key: {key}");
    }
    if let Some(footer) = footer {
        if !footer.is_empty() {
            let _ = write!(out, "\n— {footer}");
        }
    }
    // Telegram hard cap.
    out.chars().take(3_900).collect()
}

/// Timestamp helper for tests (deterministic RFC 3339 from parts).
#[must_use]
pub fn stamp(days: i64, secs: u32) -> String {
    to_rfc3339_utc(days, secs)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{render_digest, stamp};
    use eventgap_core::model::{
        fnv1a, id_from_hash, EventId, EvidenceKind, Hypothesis, HypothesisId, HypothesisStatus,
        Scored,
    };
    use std::collections::BTreeSet;

    fn fixture() -> (Hypothesis, Scored) {
        let hypothesis = Hypothesis {
            id: HypothesisId::new(id_from_hash(fnv1a(b"d1"))),
            event_id: EventId::new(id_from_hash(fnv1a(b"e1"))),
            statement: "generator hire demand unserved after flood".to_owned(),
            mechanism: "flood broke generators; hire fleets are regional".to_owned(),
            affected: vec!["generators".to_owned()],
            sic_codes: vec!["77330".to_owned()],
            geography: "uk".to_owned(),
            evidence: Vec::new(),
            evidence_kinds: [EvidenceKind::News, EvidenceKind::Formation]
                .into_iter()
                .collect::<BTreeSet<_>>(),
            confidence: 0.9,
            status: HypothesisStatus::Verified,
            created_day: 20_000,
            expires_day: 20_021,
            provenance_hash: 0,
            prompt_hash: 0,
        };
        let scored = Scored {
            hypothesis_id: hypothesis.id,
            novelty: 0.8,
            evidence: 0.67,
            addressability: 0.7,
            freshness: 1.0,
            total: 0.79,
            explanation: vec!["novelty=0.80 (cluster size 1, unseen SIC bonus)".to_owned()],
        };
        (hypothesis, scored)
    }

    #[test]
    fn digest_lists_entries_and_caps() {
        let (hypothesis, scored) = fixture();
        let text = render_digest(&[("k00001".to_owned(), hypothesis, scored)], 20_000);
        assert!(text.contains("generator hire demand unserved"));
        assert!(text.contains("verified"));
        assert!(text.contains("expires 20"));
        assert!(text.contains("key: k00001"));
        assert!(text.chars().count() <= 3_900);
    }

    #[test]
    fn stamps_render() {
        assert_eq!(stamp(1, 3_723), "1970-01-02T01:02:03Z");
    }

    #[test]
    fn footer_renders_when_present() {
        let (hypothesis, scored) = fixture();
        let entries = [("k00001".to_owned(), hypothesis, scored)];
        let text = super::render_digest_with_footer(
            &entries,
            20_000,
            Some("breaker: closed · last scrape: 3 lanes (3 ok, 0 error, 0 deferred)"),
        );
        assert!(text.contains("— breaker: closed"));
        assert!(text.chars().count() <= 3_900);
        // No footer → no separator line.
        assert!(!super::render_digest(&entries, 20_000).contains("— "));
    }
}

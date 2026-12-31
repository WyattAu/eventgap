//! Cross-verification (REQ-EVG-007): check a hypothesis against hard
//! data — Companies House formations in the hypothesis's SIC codes,
//! and live tender searches on the affected-area keywords. Each hit
//! appends an [`EvidenceRef`] of an independent kind, which is what
//! lets the gate verify.
//!
//! Verification is polite by design: at most one CH call and one
//! tenders call per hypothesis.

use eventgap_core::model::{EvidenceKind, EvidenceRef, Hypothesis};
use eventgap_scrape::ch_diff;
use eventgap_scrape::tenders;
use eventgap_scrape::transport::Fetcher;

/// Verification knobs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerifyConfig {
    /// Companies House lane on.
    pub enable_formations: bool,
    /// Tenders lane on.
    pub enable_tenders: bool,
    /// Formation lookback window (days before today).
    pub lookback_days: i64,
}

impl Default for VerifyConfig {
    fn default() -> Self {
        Self {
            enable_formations: true,
            enable_tenders: true,
            lookback_days: 7,
        }
    }
}

/// Run cross-checks for one hypothesis (mutates: appends evidence +
/// re-derives `evidence_kinds`).
pub async fn cross_verify(
    hypothesis: &mut Hypothesis,
    fetcher: &dyn Fetcher,
    ch_auth: &str,
    config: &VerifyConfig,
    today: i64,
) {
    if config.enable_formations && !ch_auth.is_empty() {
        if let Some(sic) = hypothesis.sic_codes.first().cloned() {
            let from_day = today.saturating_sub(config.lookback_days);
            match ch_diff::formations(fetcher, ch_auth, &sic, from_day, today).await {
                Ok(companies) if !companies.is_empty() => {
                    hypothesis.evidence.push(EvidenceRef {
                        kind: EvidenceKind::Formation,
                        reference: format!("ch:{sic}"),
                        note: format!(
                            "{} formations in SIC {sic} over {}d window",
                            companies.len(),
                            config.lookback_days
                        ),
                    });
                }
                Ok(_) => {
                    tracing::debug!(sic = %sic, "verify: no formations; barrier flag kept");
                }
                Err(error) => {
                    tracing::warn!(%error, sic = %sic, "verify: CH lookup failed");
                }
            }
        }
    }
    if config.enable_tenders {
        let keyword = hypothesis
            .affected
            .first()
            .cloned()
            .or_else(|| Some(hypothesis.geography.clone()))
            .filter(|word| !word.trim().is_empty());
        if let Some(keyword) = keyword {
            match tenders::search(fetcher, &keyword).await {
                Ok((notices, _)) if !notices.is_empty() => {
                    if let Some(first) = notices.first() {
                        hypothesis.evidence.push(EvidenceRef {
                            kind: EvidenceKind::Tender,
                            reference: format!("tender:{}", first.id),
                            note: format!("live notice: {}", first.title),
                        });
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "verify: tenders lookup failed");
                }
            }
        }
    }
    hypothesis.evidence_kinds = hypothesis
        .evidence
        .iter()
        .map(|reference| reference.kind)
        .collect();
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{cross_verify, VerifyConfig};
    use eventgap_core::model::{
        fnv1a, id_from_hash, EventId, EvidenceKind, Hypothesis, HypothesisId, HypothesisStatus,
    };
    use eventgap_scrape::transport::{Fetcher, Method, MockFetcher, MockReply, ScrapeError};
    use std::collections::BTreeSet;

    fn hypothesis(sic: &str) -> Hypothesis {
        Hypothesis {
            id: HypothesisId::new(id_from_hash(fnv1a(b"h"))),
            event_id: EventId::new(id_from_hash(fnv1a(b"e"))),
            statement: "generator hire demand unserved".to_owned(),
            mechanism: "flood broke generators".to_owned(),
            affected: vec!["generators".to_owned()],
            sic_codes: vec![sic.to_owned()],
            geography: "uk".to_owned(),
            evidence: Vec::new(),
            evidence_kinds: BTreeSet::new(),
            confidence: 0.9,
            status: HypothesisStatus::Draft,
            created_day: 20_000,
            expires_day: 20_021,
            provenance_hash: 0,
            prompt_hash: 0,
        }
    }

    /// A fetcher that answers every URL with one body (verification
    /// calls are keyword-built, so an echo mock keeps the test
    /// hermetic without pinning exact URLs).
    struct EchoFetcher(&'static str);

    #[async_trait::async_trait]
    impl Fetcher for EchoFetcher {
        async fn fetch_text(
            &self,
            _method: Method,
            _url: &str,
            _headers: &[(String, String)],
            _body: Option<&str>,
        ) -> Result<String, ScrapeError> {
            Ok(self.0.to_owned())
        }
    }

    const CH_BODY: &str = r#"{"items":[{"company_number":"12345678","company_name":"Rapid Generators Ltd","date_of_creation":"2026-12-28","sic_codes":["77330"]}]}"#;
    const TENDER_BODY: &str =
        r#"{"results":[{"id":"77","title":"Emergency generator hire","buyerName":"Council"}]}"#;

    #[tokio::test]
    async fn verification_adds_distinct_kinds() {
        let mut subject = hypothesis("77330");
        let fetcher = EchoFetcher(CH_BODY);
        cross_verify(
            &mut subject,
            &fetcher,
            "Basic dGVzdDo=",
            &VerifyConfig {
                enable_formations: true,
                enable_tenders: false,
                lookback_days: 7,
            },
            20_000,
        )
        .await;
        assert!(subject.evidence_kinds.contains(&EvidenceKind::Formation));
        assert_eq!(subject.evidence.len(), 1);
    }

    #[tokio::test]
    async fn both_lanes_verify() {
        let mut subject = hypothesis("77330");
        let ch_url = eventgap_scrape::ch_diff::search_url("77330", 19_993, 20_000);
        let fetcher = MockFetcher::new()
            .with(ch_url, MockReply::Body(CH_BODY.to_owned()))
            .with(
                eventgap_scrape::tenders::SEARCH_URL.to_owned(),
                MockReply::Body(TENDER_BODY.to_owned()),
            );
        cross_verify(
            &mut subject,
            &fetcher,
            "Basic dGVzdDo=",
            &VerifyConfig::default(),
            20_000,
        )
        .await;
        assert!(subject.evidence_kinds.contains(&EvidenceKind::Formation));
        assert!(subject.evidence_kinds.contains(&EvidenceKind::Tender));
    }

    #[tokio::test]
    async fn empty_formations_add_nothing() {
        let mut subject = hypothesis("77330");
        cross_verify(
            &mut subject,
            &MockFetcher::new().with(
                eventgap_scrape::ch_diff::search_url("77330", 19_993, 20_000),
                MockReply::Body(r#"{"items":[]}"#.to_owned()),
            ),
            "Basic dGVzdDo=",
            &VerifyConfig {
                enable_formations: true,
                enable_tenders: false,
                lookback_days: 7,
            },
            20_000,
        )
        .await;
        assert!(subject.evidence.is_empty());
    }
}

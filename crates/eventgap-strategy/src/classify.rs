//! Classifier pre-gate (WORK-PROGRAM #14): a cheap LLM classification
//! pass before hypothesis generation drops irrelevant events for
//! pennies. Same OpenAI-compatible seam as the hypothesizer, with a
//! dedicated `task` tag so provider-relay routes it to the small
//! model (WORK-PROGRAM #15: cascade by routing config).

use async_trait::async_trait;

use crate::Error;

/// Verdict for one event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Relevance {
    /// Keep this event for hypothesizing?
    pub relevant: bool,
    /// Model score 0.0..=1.0.
    pub score: f64,
}

/// Score at/above this keeps the event.
pub const RELEVANCE_THRESHOLD: f64 = 0.5;

const PROMPT: &str = "You filter events for a business-opportunity pipeline. \
Does the event plausibly create unserved demand or an inefficiency a small \
UK operator could serve? Reply with ONLY JSON: {\"relevant\": true|false, \"score\": 0.0-1.0}.";

/// Parse the classifier reply (fail-closed): the reply must be a
/// chat-completions body whose content is the schema JSON.
///
/// # Errors
///
/// [`Error::Llm`] on unparsable or out-of-range replies.
pub fn parse_verdict(body: &str) -> Result<Relevance, Error> {
    #[derive(serde::Deserialize)]
    struct VerdictJson {
        relevant: bool,
        score: f64,
    }
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|source| Error::Llm(format!("classifier: body not json: {source}")))?;
    let content = value
        .get("choices")
        .and_then(|choices| choices.get(0))
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(|content| content.as_str())
        .ok_or_else(|| Error::Llm("classifier: no content".to_owned()))?;
    let start = content
        .find('{')
        .ok_or_else(|| Error::Llm("classifier: no json object".to_owned()))?;
    let end = content
        .rfind('}')
        .ok_or_else(|| Error::Llm("classifier: unterminated json".to_owned()))?;
    let slice = content
        .get(start..=end)
        .ok_or_else(|| Error::Llm("classifier: bad slice".to_owned()))?;
    let verdict: VerdictJson = serde_json::from_str(slice)
        .map_err(|source| Error::Llm(format!("classifier: schema: {source}")))?;
    if !(0.0..=1.0).contains(&verdict.score) {
        return Err(Error::Llm("classifier: score out of range".to_owned()));
    }
    Ok(Relevance {
        relevant: verdict.relevant,
        score: verdict.score,
    })
}

/// The pre-gate seam.
#[async_trait]
pub trait Classifier: Send + Sync {
    /// Classify one headline+summary.
    ///
    /// # Errors
    ///
    /// Transport or schema failures (fail-closed).
    async fn classify(&self, headline: &str, summary: &str) -> Result<Relevance, Error>;
}

/// OpenAI-compatible classifier over the estate relay.
#[derive(Clone)]
pub struct RelayClassifier {
    /// Base URL (e.g. `http://127.0.0.1:8080/v1`).
    pub base_url: String,
    /// API key.
    pub api_key: String,
    /// Model (route via provider-relay `task` field to the small one).
    pub model: String,
    /// Transport.
    pub fetcher: std::sync::Arc<dyn eventgap_scrape::transport::Fetcher>,
}

impl std::fmt::Debug for RelayClassifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayClassifier")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

#[async_trait]
impl Classifier for RelayClassifier {
    async fn classify(&self, headline: &str, summary: &str) -> Result<Relevance, Error> {
        let payload = serde_json::json!({
            "model": self.model,
            "task": "eventgap.classify",
            "temperature": 0.0,
            "messages": [
                {"role": "system", "content": PROMPT},
                {"role": "user", "content": format!("EVENT: {headline}\nSUMMARY: {summary}")},
            ],
        })
        .to_string();
        let headers = vec![(
            "authorization".to_owned(),
            format!("Bearer {}", self.api_key),
        )];
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let body = self
            .fetcher
            .fetch_text(
                eventgap_scrape::transport::Method::Post,
                &url,
                &headers,
                Some(&payload),
            )
            .await
            .map_err(|source| Error::Llm(format!("relay: {source}")))?;
        parse_verdict(&body)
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

    use super::{parse_verdict, RELEVANCE_THRESHOLD};

    #[test]
    fn parses_verdict() {
        let body = r#"{"choices":[{"message":{"content":"{\"relevant\":true,\"score\":0.8}"}}]}"#;
        let verdict = parse_verdict(body).expect("parses");
        assert!(verdict.relevant);
        assert!((verdict.score - 0.8).abs() < f64::EPSILON);
        assert!(verdict.score >= RELEVANCE_THRESHOLD);
    }

    #[test]
    fn rejects_out_of_range() {
        let body = r#"{"choices":[{"message":{"content":"{\"relevant\":true,\"score\":9.0}"}}]}"#;
        assert!(parse_verdict(body).is_err());
    }
}

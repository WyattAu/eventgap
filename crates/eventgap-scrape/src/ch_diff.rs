//! Companies House advanced-search adapter (REQ-EVG-005, REQ-EVG-007).
//!
//! `GET https://api.company-information.service.gov.uk/advanced-search/
//! companies?sic_code=…&incorporated_from=…&incorporated_to=…` —
//! returns newly formed companies per SIC in a window. Authentication
//! is HTTP basic with the API key as username and an empty password;
//! the Authorization header is built by the caller from the key file
//! (`~/.config/opencode/keys/ch-api-key`) or `COMPANIES_HOUSE_API_KEY`
//! (reggap convention) and passed in — never stored in config.

use serde::Deserialize;

use eventgap_core::date::day_to_ymd;
use eventgap_core::model::{fnv1a, id_from_hash, ItemId, RawItem, SourceKind};

use crate::transport::{Fetcher, Method, ScrapeError};

/// CH API base URL.
pub const API_BASE: &str = "https://api.company-information.service.gov.uk";

/// One company row from an advanced-search response.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ChCompany {
    /// Company number (natural key).
    #[serde(default)]
    pub company_number: String,
    /// Company name.
    #[serde(default)]
    pub company_name: String,
    /// Incorporation date, `YYYY-MM-DD`.
    #[serde(default)]
    pub date_of_creation: String,
    /// SIC codes declared at incorporation.
    #[serde(default)]
    pub sic_codes: Vec<String>,
}

/// Response envelope (only the fields we keep).
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
struct ChSearchResponse {
    #[serde(default)]
    items: Vec<ChCompany>,
}

/// Build the advanced-search URL for one SIC over an inclusive day
/// window.
#[must_use]
pub fn search_url(sic_code: &str, from_day: i64, to_day: i64) -> String {
    format!(
        "{API_BASE}/advanced-search/companies?sic_code={sic_code}\
&incorporated_from={}&incorporated_to={}&size=100",
        day_to_ymd(from_day),
        day_to_ymd(to_day)
    )
}

/// Encode a byte slice as standard base64 (tiny const-table encoder —
/// avoids a dependency for one header value).
#[must_use]
pub fn base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let padding = 3 - chunk.len().min(3);
        let b0 = u32::from(chunk.first().copied().unwrap_or(0));
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        let quad = [
            usize::try_from((triple >> 18) & 0x3f).unwrap_or(0),
            usize::try_from((triple >> 12) & 0x3f).unwrap_or(0),
            usize::try_from((triple >> 6) & 0x3f).unwrap_or(0),
            usize::try_from(triple & 0x3f).unwrap_or(0),
        ];
        for (idx, slot) in quad.iter().enumerate() {
            if idx >= 4 - padding {
                out.push('=');
            } else {
                let table_byte = TABLE.get(*slot).copied().unwrap_or(b'=');
                out.push(char::from(table_byte));
            }
        }
    }
    out
}

/// Build the CH basic-auth header value from an API key.
#[must_use]
pub fn auth_header(api_key: &str) -> String {
    format!("Basic {}", base64(format!("{api_key}:").as_bytes()))
}

/// Fetch newly incorporated companies for one SIC in the window.
///
/// # Errors
///
/// Transport failures, non-success statuses, malformed JSON.
pub async fn formations(
    fetcher: &dyn Fetcher,
    auth: &str,
    sic_code: &str,
    from_day: i64,
    to_day: i64,
) -> Result<Vec<ChCompany>, ScrapeError> {
    let url = search_url(sic_code, from_day, to_day);
    let headers = vec![("authorization".to_owned(), auth.to_owned())];
    let body = fetcher
        .fetch_text(Method::Get, &url, &headers, None)
        .await?;
    let response: ChSearchResponse = serde_json::from_str(&body)
        .map_err(|e| ScrapeError::Parse(format!("ch advanced-search: {e}")))?;
    Ok(response.items)
}

/// Convert CH company rows into raw items (evidence lane
/// `Formation`, external key `ch|<company_number>`).
#[must_use]
pub fn companies_to_items(
    companies: &[ChCompany],
    sic_code: &str,
    fetched_day: i64,
) -> Vec<RawItem> {
    companies
        .iter()
        .filter(|company| !company.company_number.is_empty())
        .map(|company| {
            let external_key = format!("ch|{}", company.company_number);
            RawItem {
                id: ItemId::new(id_from_hash(fnv1a(external_key.as_bytes()))),
                source: SourceKind::CompaniesHouse,
                title: company.company_name.trim().to_owned(),
                external_key,
                url: (!company.company_number.is_empty())
                    .then(|| format!("{API_BASE}/company/{}", company.company_number)),
                summary: format!(
                    "sic: {} incorporated: {}",
                    company.sic_codes.first().map_or(sic_code, String::as_str),
                    company.date_of_creation
                ),
                published_day: eventgap_core::date::parse_day(&company.date_of_creation),
                published_rfc3339: None,
                fetched_day,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{auth_header, base64, search_url};

    #[test]
    fn base64_known_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn auth_header_shape() {
        // key "abc" → base64("abc:") = "YWJjOg=="
        assert_eq!(auth_header("abc"), "Basic YWJjOg==");
    }

    #[test]
    fn builds_search_url() {
        let from = eventgap_core::date::parse_day("2026-12-24").expect("from");
        let to = eventgap_core::date::parse_day("2026-12-31").expect("to");
        let url = search_url("62012", from, to);
        assert!(url.contains("sic_code=62012"));
        assert!(url.contains("incorporated_from=2026-12-24"));
        assert!(url.contains("incorporated_to=2026-12-31"));
    }
}

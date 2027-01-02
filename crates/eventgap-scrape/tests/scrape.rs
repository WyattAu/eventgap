#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Hermetic ingest tests over [`MockFetcher`] fixtures (REQ-EVG-005):
//! every adapter runs offline, deterministically, and the manifest
//! records what happened.

use std::collections::BTreeMap;
use std::sync::Arc;

use eventgap_scrape::config::IngestConfig;
use eventgap_scrape::run::scrape_all;
use eventgap_scrape::transport::{FetchKitFetcher, MockFetcher, MockReply};

const GDELT_BODY: &str = r#"{"articles":[
  {"url":"https://e.test/flood","title":"Flood hits grid","seendate":"20261230T090000Z","domain":"e.test"},
  {"url":"https://e.test/storm","title":"Storm closes port","seendate":"20261230T100000Z","domain":"e.test"}
]}"#;

const FEED_BODY: &str = "<?xml version=\"1.0\"?><rss><channel><item><title>Grid repairs begin</title><link>https://news.test/grid</link><pubDate>Wed, 30 Dec 2026 10:00:00 GMT</pubDate></item></channel></rss>";

const TENDER_BODY: &str = r#"{"results":[{"id":"42","title":"Generator hire framework","buyerName":"Council A","deadlineDate":"15/01/2027","publishedDate":"30/12/2026"}]}"#;

#[tokio::test]
async fn open_data_lane_licence_gate_and_json() {
    // REQ-EVG-011: terms lanes refuse without override; open lanes parse.
    let terms_config = IngestConfig::parse(
        "[[open_data]]\nname = \"appreviews\"\nurl = \"https://example.test/x\"\ntitle_fields = [\"title\"]\n",
    )
    .expect("config");
    let fetcher = Arc::new(MockFetcher::new().with(
        "https://example.test/x",
        MockReply::Body(r#"[{"id":"a1","title":"Crash on launch"}]"#.to_owned()),
    ));
    let outcome = scrape_all(
        &terms_config,
        fetcher.clone(),
        20_000,
        "2026-12-30T12:00:00Z",
        "",
    )
    .await;
    let row = outcome.manifest.sources.first().expect("lane row");
    assert!(row
        .error
        .as_deref()
        .is_some_and(|e| e.contains("ToS-constrained")));

    let open_config = IngestConfig::parse(
        "[[open_data]]\nname = \"consultations\"\nurl = \"https://example.test/consultations\"\ntitle_fields = [\"title\"]\ndate_field = \"published\"\nid_field = \"id\"\n",
    )
    .expect("config");
    let open_fetcher = Arc::new(MockFetcher::new().with(
        "https://example.test/consultations",
        MockReply::Body(
            r#"[{"id":"c9","title":"Consultation on X","published":"2026-12-29"}]"#.to_owned(),
        ),
    ));
    let outcome2 = scrape_all(
        &open_config,
        open_fetcher,
        20_000,
        "2026-12-30T12:00:00Z",
        "",
    )
    .await;
    assert_eq!(outcome2.items.len(), 1);
    assert!(outcome2
        .items
        .first()
        .expect("row")
        .external_key
        .starts_with("od:consultations|c9"));
}

#[tokio::test]
async fn full_run_offline() {
    let config = IngestConfig::parse(
        "[gdelt]\nenabled = true\nqueries = [\"flood UK\"]\n\n[[rss]]\nname = \"news\"\nurl = \"https://news.test/rss\"\n\n[tenders]\nenabled = true\nkeywords = [\"generator\"]\n",
    )
    .expect("config");
    let gdelt_url = eventgap_scrape::gdelt::article_url("flood UK", "24H", 75);
    let fetcher = MockFetcher::new()
        .with(gdelt_url, MockReply::Body(GDELT_BODY.to_owned()))
        .with(
            "https://news.test/rss",
            MockReply::Body(FEED_BODY.to_owned()),
        )
        .with(
            eventgap_scrape::tenders::SEARCH_URL.to_owned(),
            MockReply::Body(TENDER_BODY.to_owned()),
        );
    let outcome = scrape_all(
        &config,
        Arc::new(fetcher.clone()),
        20_000,
        "2026-12-30T12:00:00Z",
        "",
    )
    .await;
    // 2 gdelt + 1 rss + 1 tender; no lane errors.
    assert_eq!(outcome.items.len(), 4);
    assert!(outcome
        .manifest
        .sources
        .iter()
        .all(|record| record.error.is_none()));
    // Deterministic: identical inputs → identical items.
    let again = scrape_all(
        &config,
        Arc::new(fetcher.clone()),
        20_000,
        "2026-12-30T12:00:00Z",
        "",
    )
    .await;
    assert_eq!(outcome.items, again.items);
    // Manifest rows present per lane.
    assert_eq!(outcome.manifest.sources.len(), 3);
}

#[tokio::test]
async fn chaos_matrix_every_lane_fails_cleanly() {
    // WORK-PROGRAM #46: every adapter must survive all four failure
    // modes (HTTP status, garbage body, partial JSON, empty body)
    // with a lane error — never a panic, never silent success.
    let scenarios = [
        ("status", MockReply::Status(503)),
        ("garbage", MockReply::Body("{{{not json at all".to_owned())),
        (
            "partial",
            MockReply::Body(r#"{"articles":[{"url":"https://e.test/1""#.to_owned()),
        ),
        ("empty", MockReply::Body(String::new())),
    ];
    let gdelt_url = eventgap_scrape::gdelt::article_url("chaos", "24H", 75);
    let tender_url = eventgap_scrape::tenders::SEARCH_URL;
    for (label, reply) in scenarios {
        let fetcher = MockFetcher::new()
            .with(gdelt_url.clone(), reply.clone())
            .with(tender_url.to_owned(), reply.clone());
        let config = IngestConfig::parse(
            "[gdelt]\nenabled = true\nqueries = [\"chaos\"]\n\n[tenders]\nenabled = true\nkeywords = [\"x\"]",
        )
        .expect("config");
        let outcome = scrape_all(
            &config,
            Arc::new(fetcher),
            20_000,
            "2026-12-30T12:00:00Z",
            "",
        )
        .await;
        for record in &outcome.manifest.sources {
            assert!(
                record.error.is_some(),
                "scenario {label}: lane {} succeeded on bad input",
                record.source_id
            );
        }
        assert!(
            outcome.items.is_empty(),
            "scenario {label}: no items on bad input"
        );
    }
}

#[tokio::test]
async fn lane_error_is_recorded_not_fatal() {
    let config = IngestConfig::parse("[gdelt]\nenabled = true\nqueries = [\"x\"]").expect("config");
    let url = eventgap_scrape::gdelt::article_url("x", "24H", 75);
    let fetcher = MockFetcher::new().with(url, MockReply::Status(503));
    let outcome = scrape_all(
        &config,
        Arc::new(fetcher.clone()),
        20_000,
        "2026-12-30T12:00:00Z",
        "",
    )
    .await;
    assert!(outcome.items.is_empty());
    let record = outcome.manifest.sources.first().expect("gdelt row");
    assert_eq!(record.error.as_deref(), Some("http status 503"));
}

#[test]
fn production_fetcher_builds() {
    // The real transport constructs with its UA/retries/throttle/breaker
    // (no network).
    let fetcher = FetchKitFetcher::new();
    assert_eq!(fetcher.breaker_state(), "closed");
    assert_eq!(
        eventgap_scrape::transport::Fetcher::breaker_state(&fetcher).as_deref(),
        Some("closed")
    );
    let limited = FetchKitFetcher::with_limits(2.5, 3);
    assert_eq!(limited.breaker_state(), "closed");
}

#[tokio::test]
async fn per_lane_and_total_item_caps_are_surfaced() {
    // WORK-PROGRAM #111: caps truncate at absorb and report capped counts.
    let gdelt_url = eventgap_scrape::gdelt::article_url("flood UK", "24H", 75);
    let fetcher = MockFetcher::new()
        .with(gdelt_url, MockReply::Body(GDELT_BODY.to_owned()))
        .with(
            "https://news.test/rss",
            MockReply::Body(FEED_BODY.to_owned()),
        );
    let config = IngestConfig::parse(
        "[gdelt]\nenabled = true\nqueries = [\"flood UK\"]\n\n[[rss]]\nname = \"news\"\nurl = \"https://news.test/rss\"\n\n[budget]\nmax_items_per_lane = 1\nmax_items_total = 1\n",
    )
    .expect("config");
    let outcome = scrape_all(
        &config,
        Arc::new(fetcher),
        20_000,
        "2026-12-30T12:00:00Z",
        "",
    )
    .await;
    assert_eq!(outcome.items.len(), 1);
    let gdelt_row = outcome
        .manifest
        .sources
        .iter()
        .find(|record| record.source_id.starts_with("gdelt:"))
        .expect("gdelt row");
    assert_eq!(gdelt_row.items, 1);
    assert_eq!(gdelt_row.capped, 1);
    assert_eq!(gdelt_row.skipped, 1);
    let rss_row = outcome
        .manifest
        .sources
        .iter()
        .find(|record| record.source_id == "rss:news")
        .expect("rss row");
    assert_eq!(rss_row.items, 0);
    assert_eq!(rss_row.capped, 1);
}

#[tokio::test]
async fn lane_budget_defers_extra_lanes() {
    // WORK-PROGRAM #26: max_lanes caps launched lanes; extras are deferred.
    let gdelt_url = eventgap_scrape::gdelt::article_url("flood UK", "24H", 75);
    let fetcher = MockFetcher::new()
        .with(gdelt_url, MockReply::Body(GDELT_BODY.to_owned()))
        .with(
            "https://news.test/rss",
            MockReply::Body(FEED_BODY.to_owned()),
        );
    let config = IngestConfig::parse(
        "[gdelt]\nenabled = true\nqueries = [\"flood UK\"]\n\n[[rss]]\nname = \"news\"\nurl = \"https://news.test/rss\"\n\n[budget]\nmax_lanes = 1\n",
    )
    .expect("config");
    let outcome = scrape_all(
        &config,
        Arc::new(fetcher),
        20_000,
        "2026-12-30T12:00:00Z",
        "",
    )
    .await;
    assert_eq!(outcome.manifest.sources.len(), 1);
    assert_eq!(outcome.manifest.deferred, vec!["rss:news".to_owned()]);
    // The breaker state is surfaced in the manifest (#35).
    assert_eq!(outcome.manifest.breaker, None);
}

#[test]
fn complaints_lane_reads_problemminer_fixture() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("findings-index.json");
    let payload = serde_json::json!({
        "findings": {
            "k1": {"id": "f1", "problem_label": "fax onboarding",
                    "quote": "still by fax", "url": "https://hn.test/1",
                    "fetched_on": "2026-12-29"}
        }
    });
    estate_data_kit::save_with_stamp(
        &path,
        "problemminer.findings-index.v1",
        &payload,
        "2026-12-30T00:00:00Z",
    )
    .expect("fixture saved");
    let items = eventgap_scrape::complaints::load_findings(&path, 20_000).expect("loads");
    assert_eq!(items.len(), 1);
    assert_eq!(items.first().expect("one").external_key, "pm|f1");
}

#[test]
fn store_merge_dedupes() {
    let config =
        IngestConfig::parse("[gdelt]\nenabled = true\nqueries = [\"flood UK\"]").expect("cfg");
    let url = eventgap_scrape::gdelt::article_url("flood UK", "24H", 75);
    let fetcher = MockFetcher::new().with(url, MockReply::Body(GDELT_BODY.to_owned()));
    // scrape_all is async; block via a tiny runtime-free path: items
    // are produced deterministically, so re-run through the merge API.
    let outcome = tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(scrape_all(
            &config,
            Arc::new(fetcher.clone()),
            20_000,
            "2026-12-30T12:00:00Z",
            "",
        ));
    let store: BTreeMap<String, eventgap_core::model::RawItem> = BTreeMap::new();
    let (merged, fresh) = eventgap_core::store::merge_items(store, outcome.items.clone());
    assert_eq!(fresh, 2);
    let (merged2, fresh2) = eventgap_core::store::merge_items(merged, outcome.items);
    assert_eq!(fresh2, 0);
    assert_eq!(merged2.len(), 2);
}

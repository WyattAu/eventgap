//! Integration tests over the real binary (`CARGO_BIN_EXE_*`): the
//! rank → digest → outcome → review loop runs offline against a
//! state dir seeded via the estate.data store API. No network.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use eventgap_core::model::{
    fnv1a, id_from_hash, key_for, EventId, EvidenceKind, Hypothesis, HypothesisId,
    HypothesisStatus, ItemId, RawItem, SourceKind,
};
use eventgap_core::store::Store;
use eventgap_scrape::manifest::{RunManifest, SourceRecord};

fn state_fixture(dir: &Path) -> String {
    let store = Store::new(dir);
    let hypothesis = Hypothesis {
        id: HypothesisId::new(id_from_hash(fnv1a(b"fixture-h1"))),
        event_id: EventId::new(id_from_hash(fnv1a(b"fixture-e1"))),
        statement: "generator hire demand unserved after flood".to_owned(),
        mechanism: "flood broke generators".to_owned(),
        affected: vec!["generators".to_owned()],
        sic_codes: vec!["77330".to_owned()],
        geography: "uk".to_owned(),
        evidence: Vec::new(),
        evidence_kinds: [EvidenceKind::News, EvidenceKind::Formation]
            .into_iter()
            .collect(),
        confidence: 0.9,
        status: HypothesisStatus::Verified,
        created_day: 20_000,
        expires_day: 20_021,
        provenance_hash: 0,
        prompt_hash: 0,
    };
    let key = key_for(fnv1a(b"fixture-h1"));
    let mut map: BTreeMap<String, Hypothesis> = BTreeMap::new();
    map.insert(key.clone(), hypothesis);
    store
        .save(
            eventgap_core::store::HYPOTHESES_KIND,
            &map,
            "2026-12-30T00:00:00Z",
        )
        .expect("seed hypotheses");
    key
}

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_eventgap"))
}

#[test]
fn rank_lists_verified_and_digest_renders() {
    let dir = tempfile::tempdir().expect("tempdir");
    let _key = state_fixture(dir.path());
    let out = bin()
        .args([
            "--state-dir",
            dir.path().to_str().expect("utf8"),
            "rank",
            "--top",
            "3",
        ])
        .output()
        .expect("binary runs");
    assert!(out.status.success(), "rank failed: {:?}", out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("generator hire"), "rank output: {stdout}");

    let digest = bin()
        .args(["--state-dir", dir.path().to_str().expect("utf8"), "digest"])
        .output()
        .expect("binary runs");
    assert!(digest.status.success());
    let digest_out = String::from_utf8_lossy(&digest.stdout);
    assert!(digest_out.contains("eventgap · 1 opportunities"));
    assert!(digest_out.contains("key: "));
}

#[test]
fn outcome_flips_status_and_review_reports() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = state_fixture(dir.path());
    let review_path = dir.path().join("review.json");
    std::fs::write(
        &review_path,
        format!(
            r#"{{"reviews":[{{"id":"{key}","verdict":"hit","notes":"tested locally, real"}}]}}"#
        ),
    )
    .expect("review file");
    let out = bin()
        .args([
            "--state-dir",
            dir.path().to_str().expect("utf8"),
            "outcome",
            "--review",
            review_path.to_str().expect("utf8"),
        ])
        .output()
        .expect("binary runs");
    assert!(out.status.success(), "outcome failed: {:?}", out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("1 applied"));

    // Unknown key is counted, not fatal.
    let unknown = dir.path().join("unknown.json");
    std::fs::write(&unknown, r#"{"reviews":[{"id":"nope","verdict":"miss"}]}"#).expect("write");
    let out2 = bin()
        .args([
            "--state-dir",
            dir.path().to_str().expect("utf8"),
            "outcome",
            "--review",
            unknown.to_str().expect("utf8"),
        ])
        .output()
        .expect("binary runs");
    assert!(out2.status.success());
    assert!(String::from_utf8_lossy(&out2.stdout).contains("1 unknown"));
}

#[test]
fn empty_state_is_friendly() {
    let dir = tempfile::tempdir().expect("tempdir");
    let out = bin()
        .args(["--state-dir", dir.path().to_str().expect("utf8"), "rank"])
        .output()
        .expect("binary runs");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("nothing verified"));
}

fn seed_item(store: &Store, key: &str, title: &str) {
    let item = RawItem {
        id: ItemId::new(id_from_hash(fnv1a(key.as_bytes()))),
        source: SourceKind::Gdelt,
        title: title.to_owned(),
        external_key: key.to_owned(),
        url: Some(format!("https://e.test/{key}")),
        summary: String::new(),
        published_day: Some(20_000),
        published_rfc3339: None,
        fetched_day: 20_000,
    };
    let mut items: BTreeMap<String, RawItem> = store
        .load(eventgap_core::store::ITEMS_KIND)
        .expect("load items");
    items.insert(key_for(fnv1a(key.as_bytes())), item);
    store
        .save(
            eventgap_core::store::ITEMS_KIND,
            &items,
            "2026-12-30T00:00:00Z",
        )
        .expect("seed items");
}

#[test]
fn analyze_checkpoints_and_reuses_events() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Store::new(dir.path());
    seed_item(&store, "gdelt|https://e.test/flood", "Flood hits grid");
    let config = dir.path().join("sources.toml");
    std::fs::write(&config, "").expect("config");
    let state = dir.path().to_str().expect("utf8");
    let config_arg = config.to_str().expect("utf8");

    let first = bin()
        .args([
            "--state-dir",
            state,
            "analyze",
            "--config",
            config_arg,
            "--now",
            "2026-12-31T00:00:00Z",
            "--fake",
        ])
        .output()
        .expect("binary runs");
    assert!(first.status.success(), "analyze failed: {:?}", first.stderr);
    let first_out = String::from_utf8_lossy(&first.stdout);
    assert!(
        first_out.contains("1 events (0 from checkpoint)"),
        "{first_out}"
    );

    let second = bin()
        .args([
            "--state-dir",
            state,
            "analyze",
            "--config",
            config_arg,
            "--now",
            "2026-12-31T00:00:00Z",
            "--fake",
        ])
        .output()
        .expect("binary runs");
    assert!(second.status.success());
    let second_out = String::from_utf8_lossy(&second.stdout);
    assert!(
        second_out.contains("1 events (1 from checkpoint)"),
        "{second_out}"
    );
    assert!(dir
        .path()
        .join(format!(
            "{}.json",
            eventgap_core::store::ANALYZE_PROGRESS_KIND
        ))
        .exists());
}

#[test]
fn analyze_budget_caps_llm_calls() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Store::new(dir.path());
    seed_item(&store, "gdelt|https://e.test/flood", "Flood hits grid");
    seed_item(&store, "gdelt|https://e.test/storm", "Storm closes port");
    let config = dir.path().join("sources.toml");
    std::fs::write(&config, "[budget]\nmax_llm_calls = 1\n").expect("config");
    let out = bin()
        .args([
            "--state-dir",
            dir.path().to_str().expect("utf8"),
            "analyze",
            "--config",
            config.to_str().expect("utf8"),
            "--now",
            "2026-12-31T00:00:00Z",
            "--fake",
        ])
        .output()
        .expect("binary runs");
    assert!(out.status.success(), "analyze failed: {:?}", out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("1 calls"), "{stdout}");
    assert!(stdout.contains("llm budget exhausted"), "{stdout}");
}

#[test]
fn digest_carries_breaker_and_lane_footer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let _key = state_fixture(dir.path());
    let rank = bin()
        .args([
            "--state-dir",
            dir.path().to_str().expect("utf8"),
            "rank",
            "--top",
            "3",
        ])
        .output()
        .expect("binary runs");
    assert!(rank.status.success(), "rank failed: {:?}", rank.stderr);
    let runs_dir = dir.path().join("runs");
    std::fs::create_dir_all(&runs_dir).expect("runs dir");
    let manifest = RunManifest {
        scraped_at: "2026-12-30T06:10:00Z".to_owned(),
        sources: vec![SourceRecord {
            source_id: "rss:news".to_owned(),
            items: 4,
            skipped: 0,
            error: None,
            capped: 0,
        }],
        total_new: 4,
        total_items: 4,
        deferred: vec!["gdelt:flood".to_owned()],
        breaker: Some("closed".to_owned()),
    };
    estate_data_kit::save_with_stamp(
        &runs_dir.join("2026-12-30T06-10-00Z.manifest.json"),
        eventgap_core::store::MANIFEST_KIND,
        &manifest,
        "2026-12-30T06:10:00Z",
    )
    .expect("manifest saved");
    let digest = bin()
        .args(["--state-dir", dir.path().to_str().expect("utf8"), "digest"])
        .output()
        .expect("binary runs");
    assert!(digest.status.success());
    let out = String::from_utf8_lossy(&digest.stdout);
    assert!(out.contains("breaker: closed"), "{out}");
    assert!(out.contains("last scrape: 1 lanes"), "{out}");
}

#[test]
fn archive_moves_old_terminal_hypotheses() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = state_fixture(dir.path());
    let store = Store::new(dir.path());
    let mut live = store.load_hypotheses().expect("load hypotheses");
    let mut expired = live.remove(&key).expect("fixture hypothesis");
    expired.status = HypothesisStatus::Expired;
    expired.expires_day = 20_021;
    live.insert(key, expired);
    store
        .save(
            eventgap_core::store::HYPOTHESES_KIND,
            &live,
            "2026-12-30T00:00:00Z",
        )
        .expect("save");
    let out = bin()
        .args([
            "--state-dir",
            dir.path().to_str().expect("utf8"),
            "archive",
            "--before-days",
            "10",
        ])
        .output()
        .expect("binary runs");
    assert!(out.status.success(), "archive failed: {:?}", out.stderr);
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 hypotheses moved"));
    assert!(store.load_hypotheses().expect("load").is_empty());
}

#[test]
fn kill_switch_file_and_env_refuse_runs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let _key = state_fixture(dir.path());
    std::fs::write(dir.path().join("KILL"), "").expect("kill file");
    let out = bin()
        .args(["--state-dir", dir.path().to_str().expect("utf8"), "archive"])
        .output()
        .expect("binary runs");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("kill switch active"));

    let dir2 = tempfile::tempdir().expect("tempdir");
    let config = dir2.path().join("sources.toml");
    std::fs::write(&config, "").expect("config");
    let out2 = bin()
        .env("EVENTGAP_KILL_SWITCH", "1")
        .args([
            "--state-dir",
            dir2.path().to_str().expect("utf8"),
            "scrape",
            "--config",
            config.to_str().expect("utf8"),
        ])
        .output()
        .expect("binary runs");
    assert!(!out2.status.success());
    assert!(String::from_utf8_lossy(&out2.stderr).contains("kill switch active"));
}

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
    fnv1a, id_from_hash, key_for, EventId, EvidenceKind, Hypothesis, HypothesisId, HypothesisStatus,
};
use eventgap_core::store::Store;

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

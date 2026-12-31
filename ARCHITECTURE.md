# Architecture

Why this repo is shaped the way it is. Day-to-day: [README](README.md);
estate-wide contract:
[OMNI-CORE](https://github.com/WyattAu/engineering-standards/blob/main/OMNI-CORE.md).

## Principles

1. **The pipeline is the contract.** `scrape → analyze → rank →
   digest → outcome`; each step reads and writes estate.data
   envelopes, nothing else. `make ci` green ⇒ CI green.
2. **Normalize at ingest.** Every adapter produces the same `RawItem`
   (REQ-EVG-001); clustering, ranking, and digests never learn where a
   field came from.
3. **Parse-only adapters behind an injected transport.** The network
   is a seam (`eventgap-scrape::Fetcher`); every ingest test runs
   offline against `MockFetcher` fixtures (REQ-EVG-005).
4. **The LLM is a seam too.** `eventgap-analyze::Hypothesizer` has two
   implementations: `FakeHypothesizer` (deterministic, offline) and
   `RelayHypothesizer` (OpenAI-compatible, aimed at the estate
   `provider-relay`). Model replies are schema-validated, fail-closed
   (REQ-EVG-004).
5. **Deterministic ids.** Item/event/hypothesis ids are FNV-1a hashes
   of natural keys — re-runs over the same inputs produce identical
   stores and stable diffs.
6. **Evidence over vibes.** The gate verifies only with ≥2 *distinct*
   evidence kinds; scoring is explainable (every factor + contribution
   is in the output, REQ-EVG-008); outcomes are recorded so prompts
   improve (REQ-EVG-010).

## Layout

```
eventgap/
├── Cargo.toml              workspace + [workspace.lints] (single lint source)
├── crates/
│   ├── eventgap-core/      L0: model, dates (total parsers), normalize, estate.data stores
│   ├── eventgap-scrape/    L2: Fetcher seam + gdelt/rss/ch/tenders/complaints adapters + manifests
│   ├── eventgap-analyze/   L1/L2: clustering, hypothesis seam, cross-verify, evidence gate
│   ├── eventgap-rank/      L0/L1: explainable weighted scoring + profiles
│   ├── eventgap-notify/    digest rendering + alertkit Telegram sink
│   └── eventgap-cli/       binary: scrape/analyze/rank/digest/outcome/review/run
├── xtask/                  gate runner (coverage etc.)
├── .forgejo/workflows/     canonical CI (vendored kit-fj-v3, tier b)
└── docs/adr/               decisions (0009 composition, 0010 gate+expiry)
```

## State (estate.data v1, one file per kind)

| Kind | Payload |
|---|---|
| `eventgap.items.v1` | `BTreeMap<key, RawItem>` |
| `eventgap.events.v1` | `BTreeMap<key, Event>` |
| `eventgap.hypotheses.v1` | `BTreeMap<key, Hypothesis>` |
| `eventgap.scored.v1` | `BTreeMap<key, Scored>` |
| `eventgap.outcomes.v1` | `BTreeMap<key, Outcome>` |
| `eventgap.run-manifest.v1` | per-run artifacts under `runs/` |

Loader policy: missing → fresh start; wrong `fmt`/`kind` → hard
error; newer `ver` / corrupt → loud empty start (the kit logs; see
ADR-0013 of opphub for the shared rationale).

## Keys and secrets

Auth material never lives in config files. Header values are built at
run time from env (`COMPANIES_HOUSE_API_KEY`, `EVENTGAP_LLM_API_KEY`)
or the estate key-file pattern (`~/.config/opencode/keys/…`), and are
never logged. `sources.toml` and `profile.toml` carry structure only.

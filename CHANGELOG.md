# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.0] - 2026-12-31

### Added

- Pipeline: `scrape → analyze → rank → digest → outcome` CLI over a
  crate workspace (`eventgap-core/scrape/analyze/rank/notify/cli`).
- Ingest lanes: GDELT 2.0, RSS 2.0/Atom, Companies House
  advanced-search (formations by SIC), Contracts Finder notices,
  problem-miner findings index (dogfooded, read-only).
- Estate.data v1 stores via `estate-data-kit`; deterministic ids
  (FNV-1a of natural keys); per-run manifests under `runs/`.
- Hypothesis seam: `FakeHypothesizer` (deterministic) +
  `RelayHypothesizer` (OpenAI-compatible, estate provider-relay);
  schema-validated, fail-closed.
- Evidence gate: ≥2 distinct evidence kinds + confidence floor;
  cross-verification against CH formations and live tenders.
- Explainable ranking (`eventgap-rank`): weights profile validation,
  per-factor explanations, stable ordering.
- Telegram digests via `alertkit`; outcome/review commands for the
  eval corpus.
- CI: Forgejo canonical (vendored kit-fj-v3, tier b), GitHub
  archived; contract/fmt/clippy/nextest/vet gates via `make ci`.

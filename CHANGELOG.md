# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- Wave H — operational controls closing the wave-F remainder:
  - Half-life lane scheduling + data-quality auto-pause over the new
    `eventgap.lane-runs.v1` envelope (`eventgap-core::ops::LaneHistory`,
    `eventgap-scrape::schedule`).
  - Kill switch (`EVENTGAP_KILL_SWITCH` / `<state-dir>/KILL`) and
    `[budget]` caps (`max_lanes`, `max_items_per_lane`,
    `max_items_total`, `max_llm_calls`, `max_llm_tokens`); per-lane and
    total item caps surface `capped`/`skipped` in manifests.
  - fetch-kit `ThrottleMiddleware` (per-host, `EVENTGAP_THROTTLE_RPS`)
    and circuit breaker wiring; breaker state in `manifest.breaker` and
    the digest footer (`eventgap-notify::render_digest_with_footer`).
  - Relay token-usage passthrough (`parse_usage`,
    `Hypothesizer::hypothesize_metered`) into the
    `eventgap.llm-usage.v1` envelope.
  - Analyze checkpointing in `eventgap.analyze-progress.v1` (per-event
    provenance fingerprint, incremental saves, CLI reuse).
  - `eventgap archive --before-days N` wired into the CLI.
  - LaneInfo registry (`eventgap-scrape::lane_info`; exec-core Driver
    deliberately not adopted — no in-process scheduler).
  - `make miri` (offload to hosting01 via `scripts/miri.sh`) and
    `make compile-budget` (`scripts/compile-budget.sh`, 300s budget).
- Tests: lane history/scheduling, schedule filtering, caps, breaker
  state, usage parsing, checkpoint reuse, budget caps, digest footer,
  archive, kill switch.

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

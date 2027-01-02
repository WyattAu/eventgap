# eventgap work program — all discussed items, mapped

Rule (operator directive): every discussed item is either **implemented**
or **blocked with the exact unblock condition**. No item is dropped
without evidence. Statuses: `done` | `wave-A..G` (delivered in that
wave's commit — repo history is the evidence) | `blocked(<condition>)` |
`declined(evidence)`.

## Round 1 (items 1–68)

| # | Item | Status | Where / unblock |
|---|---|---|---|
| 1 | FreshRSS greader lane | wave-D | adapter; live needs greader auth header support (lane header passthrough exists) |
| 2 | Planning/permit portals | wave-D | adapter (gov planning data, keyless) |
| 3 | Insolvency notices | wave-D | adapter (Insolvency Service) |
| 4 | Job-posting open datasets (Adzuna/OJO) | wave-D | adapter; OJO is open CSV |
| 5 | Grant/subsidy feeds (UKRI) | wave-D | adapter |
| 6 | Gov consultations | wave-D | adapter |
| 7 | Utility outage feeds (NESO) | wave-D | adapter |
| 8 | Freight/shipping news lanes | wave-D | rss keyword lane config (no new code) |
| 9 | Met Office warnings | wave-D | adapter (DataPoint API needs key → blocked-live until key file exists) |
| 10 | Prediction-market triggers | wave-D | adapter (public APIs; poll-only) |
| 11 | GitHub/StackOverflow surge detection | wave-D | adapter via gh api (token from gh config) |
| 12 | Competitor pricing-page diffs | wave-D | fetch + hash diff lane; target list in config |
| 13 | SIC/ontology mapping | wave-E | strategy: sic_terms table seeded from estate-registries terms.json |
| 14 | Classifier pre-gate | wave-E | classify seam (provider-relay `task: eventgap.classify`) |
| 15 | Cascade routing (task field on classify+hypothesize bodies) | done |
| 16 | Adaptive cluster threshold | wave-C | per-lane threshold config + metric emit |
| 17 | Event-class template library | wave-E | templates.toml with deterministic seeds |
| 18 | Backtest labeling (strategy::backtest::label) | done |
| 19 | Brier scoring (strategy::backtest::brier) | done |
| 20 | Cross-lane triads | wave-C | triad detector in cluster pass |
| 21 | Region resolution (strategy::geo) | done |
| 22 | Embedding dedupe | blocked(until first non-English lane enabled — evidence: all lanes EN today) |
| 23 | Price-dispersion lane | wave-D | fetch+hash differential; feeds demand-arb input schema |
| 24 | ε-greedy lane bandit (strategy::bandit) | done |
| 25 | Half-life scheduling | done (eventgap-core ops::LaneHistory, eventgap-scrape schedule, lane-runs envelope) |
| 26 | Kill-switch + budget caps | done (policy::kill_switch_check + IngestConfig [budget] caps) |
| 27 | outreachkit drafts on hits | blocked(until first live verified hit with consent flow — operator-approval-loop wiring) |
| 28 | demand-arb scoring pass | wave-E | optional scorer hook on verified set |
| 29 | Public/private split | blocked(at public release; opensource-pipeline pass) |
| 30 | Weekly self-audit cron | done (scripts/self-audit.sh + ops/eventgap-watchdog.timer) |
| 31 | Prediction-market correlation study | blocked(needs 4+ weeks of stored predictions — data collection starts wave-D) |
| 32 | Golden fixture capture | wave-D | scripts/capture-fixtures.sh (opphub pattern) |
| 33 | Throttle middleware | done (fetch-kit ThrottleMiddleware wired, EVENTGAP_THROTTLE_RPS) |
| 34 | Prompt-injection hardening | wave-C | sanitize pass on item text + strict schema (already fail-closed) |
| 35 | Breaker surfacing | done (manifest.breaker + digest footer via policy::digest_footer) |
| 36 | Retention/archive | done (run_archive + ARCHIVE_KIND) |
| 37 | Token budget envelope | done (parse_usage + hypothesize_metered, llm-usage envelope, max_llm_calls/tokens) |
| 38 | Robots compliance reuse | wave-D | borrow problem-miner policy in any HTML lane |
| 39 | Supply-chain gates | blocked(at public release; gitleaks/cargo-audit wired then) |
| 40 | Timezone corpus | wave-C | frozen RFC822 edge fixtures |
| 41 | Fuzz parsers (rss/tenders) | wave-C | fuzz targets |
| 42 | Golden E2E contract | wave-C | frozen snapshot dir → byte-compare |
| 43 | Mutation testing on gate | wave-C | mutants.sh targeting gate.rs/rank |
| 44 | Tier-A carve-out on hosting01 | done (scripts/miri.sh + make miri via offload-build.sh; live run on hosting01: core 16/16 + rank 5/5 under miri, 2027-01-02) |
| 45 | Proptest invariants exhaustive | wave-C | merge idempotence/gate monotonicity props |
| 46 | Chaos fixture matrix | wave-C | shared MockFetcher failure modes |
| 47 | Kill O(n·m) lookups | wave-C | id→item map in analyze/rank |
| 48 | Cache token sets | wave-C | cluster pass precompute |
| 49 | Parallel lane fetching | wave-C | tokio join + stable sort |
| 50 | Bounded LLM concurrency | wave-C | semaphore in analyze |
| 51 | Store sharding | blocked(items < 50k — evidence: measure first) |
| 52 | Dependency diet (core serde_json) | wave-C | move store serialization dep edge |
| 53 | Compile-time budget | done (scripts/compile-budget.sh + make compile-budget, 300s budget; cold workspace check measured 459s on the shared workstation → offload rule applies) |
| 54 | uring-kit only if hot loop | blocked(no hot loop — evidence: batch lanes only) |
| 55 | clippy.toml + exception file | wave-C |
| 56 | eventgap-mcp | done (stdio JSON-RPC server, tested) |
| 57 | feedkit bus publishing | blocked(argus bus endpoint/transport decision — argus integration review) |
| 58 | Kit extraction at ≥3 consumers | blocked(evidence: 1 consumer today) |
| 59 | Scheduler home on services01 | done (ops/ units + README; deploy waits on first green CI run) |
| 60 | Schema migrations | done (envelope ver policy; ADR) |

## Round 2 (items 69–118)

| # | Item | Status | Where / unblock |
|---|---|---|---|
| 69 | Land Registry price-paid lane | wave-D | CSV/open data adapter |
| 70 | Tribunal database lane | wave-D | adapter |
| 71 | Procurement award notices | wave-D | adapter (awards vs tenders) |
| 72 | Patent filings (EPO OPS) | wave-D | adapter; live needs OPS key → key-file convention |
| 73 | Standards drafts (BSI/ISO) | wave-D | rss/api lane |
| 74 | Charity Commission filings | wave-D | adapter |
| 75 | App-store review mining | wave-D | adapter; licence-gated (ToS) — disabled by default |
| 76 | GDELT GKG lane | wave-D | adapter (same API family) |
| 77 | ONS births/deaths baseline | wave-D | adapter (monthly CSV) |
| 78 | Crowdfunding surges | wave-D | rss/adapter; licence-gated |
| 79 | FCA warning list | wave-D | adapter |
| 80 | HSE/EA incident feeds | wave-D | adapter |
| 81 | PSC ownership graph | wave-C | analyze/graph.rs (PSC API + propagation) |
| 82 | Difference-in-differences controls | wave-C | analyze/controls.rs |
| 83 | Tone-delta triggering | wave-C | gdelt tone parse + weight |
| 84 | Entity centrality | wave-C | graph centrality weight |
| 85 | Simhash vs full archive | wave-C | archive simhash index |
| 86 | Seasonality decomposition | wave-C | weekday/month bins |
| 87 | Calibration curve + error (strategy::calibration) | done |
| 88 | Ensemble agreement filter (strategy::ensemble) | done |
| 89 | Market sizing (strategy::sizing, Decimal money) | done |
| 90 | Lead-time prediction (strategy::leadtime) | done |
| 91 | Crowding/saturation tracking | wave-C | formations-in-hypothesis counter |
| 92 | Thesis ledger + rollup (strategy::paper::rollup) | done |
| 93 | Deployment-stage gate + PaperTrade (strategy::paper) | done |
| 94 | Playbooks with specificity + regulatory dep (strategy::playbook) | done |
| 95 | WTP probes | blocked(needs a live verified hit to probe) |
| 96 | Regulatory dependency (playbook field) | done |
| 97 | Idempotent digest sends (SENDS_KIND keyed to day) | done | send/review keyed to run id |
| 98 | Dead-man watchdog | wave-A (ops units) | deploy after push |
| 99 | Analyze checkpointing | done (analyze-progress envelope, fingerprint-gated reuse in CLI) |
| 100 | Clock-skew guard (CLOCK_KIND backwards-jump warn) | done | dual-clock compare |
| 101 | Data-quality auto-pause | done (schedule::filter_config skip-ratio pause + re-probe after max_gap) |
| 102 | Licence register as enable-gate | wave-A (docs/LICENCES.md) + wave-D (config enforcement) |
| 103 | Capacity preflight (df -k, 100MiB floor) | done | free-space check |
| 104 | Backup doctrine | wave-A (ops/README) + scripts/backup-snapshot.sh |
| 105 | Adversarial fixture suite | wave-C | red-team gate fixtures |
| 106 | Provenance hashes | wave-C | event snapshot hash on hypothesis |
| 107 | Differential Fake-vs-Relay | wave-C | scripted transport test |
| 108 | Reviewer-the-reviewer | wave-E | outcome-note quality gate |
| 109 | Frozen prompt snapshots | wave-C | prompt text hash in store |
| 110 | Feature-gate network stack | wave-C | `net` feature on scrape |
| 111 | Per-lane item caps | done (absorb-level cap, SourceRecord.capped surfaced) |
| 112 | Allocation audit (dhat) | blocked(after first live run — needs real profile) |
| 113 | complexity gate (scripts/complexity.sh + make complexity, budget 700) | done |
| 114 | Binary envelope option | blocked(store < 100MB — evidence: measure) |
| 115 | Two-speed build loop | wave-C | make fast |
| 116 | conformance-kit on stores | declined(evidence: conformance-kit is a quant.fixture.v1 numeric-tolerance harness; eventgap stores are categorical estate.data envelopes already validated by estate-data-kit loaders) |
| 117 | tape-kit capture/replay | declined(evidence: tape-kit is an OHLCV market-data tape format (fixed-point prices, monotonic timestamps), not HTTP capture/replay; eventgap has no price series to tape — hermetic MockFetcher fixtures cover replay) |
| 118 | exec-core Driver + LaneInfo | done (lane_info registry; Driver not adopted — no in-process scheduler) |

## Round 1 meta already done in v0

Prompts in-repo (61), `make context` (67), CI reshaping (65), registries
(64), capability dedupe (68), eventgap into estate.yml — done wave-A/F.

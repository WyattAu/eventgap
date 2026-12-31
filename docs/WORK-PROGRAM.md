# eventgap work program — all discussed items, mapped

Rule (operator directive): every discussed item is either **implemented**
or **blocked with the exact unblock condition**. No item is dropped
without evidence. Statuses: `done` | `wave-C..G` (code scheduled, in
repo order below) | `blocked(<condition>)`.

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
| 15 | Cascade routing | wave-E | provider-relay task config file shipped; no code |
| 16 | Adaptive cluster threshold | wave-C | per-lane threshold config + metric emit |
| 17 | Event-class template library | wave-E | templates.toml with deterministic seeds |
| 18 | Historical backtest lane | wave-E | backtest cmd replaying fixtures vs CH data |
| 19 | Brier scoring | wave-E | proper score over backtest/live outcomes |
| 20 | Cross-lane triads | wave-C | triad detector in cluster pass |
| 21 | Geo refinement (NUTS/postcode) | wave-E | geo field schema + region table |
| 22 | Embedding dedupe | blocked(until first non-English lane enabled — evidence: all lanes EN today) |
| 23 | Price-dispersion lane | wave-D | fetch+hash differential; feeds demand-arb input schema |
| 24 | Lane portfolio bandit | wave-E | ε-greedy over lane hit-rates from outcomes |
| 25 | Half-life scheduling | wave-F | cadence field + timer multipliers |
| 26 | Per-lane kill-switch + budget caps | wave-F | budget envelope enforcement |
| 27 | outreachkit drafts on hits | blocked(until first live verified hit with consent flow — operator-approval-loop wiring) |
| 28 | demand-arb scoring pass | wave-E | optional scorer hook on verified set |
| 29 | Public/private split | blocked(at public release; opensource-pipeline pass) |
| 30 | Weekly self-audit cron | wave-A (scripts/self-audit.sh) + wave-F (timer) |
| 31 | Prediction-market correlation study | blocked(needs 4+ weeks of stored predictions — data collection starts wave-D) |
| 32 | Golden fixture capture | wave-D | scripts/capture-fixtures.sh (opphub pattern) |
| 33 | Throttle middleware | wave-F | fetch-kit ThrottleMiddleware wiring |
| 34 | Prompt-injection hardening | wave-C | sanitize pass on item text + strict schema (already fail-closed) |
| 35 | Breaker surfacing | wave-F | CircuitBreaker + lane health in digest footer |
| 36 | Retention/compaction | wave-F | archive command + retention policy |
| 37 | Token budget envelope | wave-F | run counters in manifest; analyze refuses past budget |
| 38 | Robots compliance reuse | wave-D | borrow problem-miner policy in any HTML lane |
| 39 | Supply-chain gates | blocked(at public release; gitleaks/cargo-audit wired then) |
| 40 | Timezone corpus | wave-C | frozen RFC822 edge fixtures |
| 41 | Fuzz parsers (rss/tenders) | wave-C | fuzz targets |
| 42 | Golden E2E contract | wave-C | frozen snapshot dir → byte-compare |
| 43 | Mutation testing on gate | wave-C | mutants.sh targeting gate.rs/rank |
| 44 | Tier-A carve-out on hosting01 | wave-F | miri job via offload-build.sh |
| 45 | Proptest invariants exhaustive | wave-C | merge idempotence/gate monotonicity props |
| 46 | Chaos fixture matrix | wave-C | shared MockFetcher failure modes |
| 47 | Kill O(n·m) lookups | wave-C | id→item map in analyze/rank |
| 48 | Cache token sets | wave-C | cluster pass precompute |
| 49 | Parallel lane fetching | wave-C | tokio join + stable sort |
| 50 | Bounded LLM concurrency | wave-C | semaphore in analyze |
| 51 | Store sharding | blocked(items < 50k — evidence: measure first) |
| 52 | Dependency diet (core serde_json) | wave-C | move store serialization dep edge |
| 53 | Compile-time budget | wave-F | measure make ci; offload if >5min |
| 54 | uring-kit only if hot loop | blocked(no hot loop — evidence: batch lanes only) |
| 55 | clippy.toml + exception file | wave-C |
| 56 | eventgap-mcp | wave-G | stdio JSON-RPC server (osint-kit pattern) |
| 57 | feedkit bus publishing | wave-G | Scored → argus bus adapter |
| 58 | Kit extraction at ≥3 consumers | blocked(evidence: 1 consumer today) |
| 59 | Scheduler home on services01 | wave-F | ops/ units (deploy after push) |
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
| 87 | Confidence calibration | wave-E | curve from outcomes |
| 88 | Model-disagreement ensemble | wave-E | second hypothesizer pass + intersect |
| 89 | Opportunity sizing (ONS turnover) | wave-E | static table + estimator |
| 90 | Lead-time models | wave-E | per-class distributions |
| 91 | Crowding/saturation tracking | wave-C | formations-in-hypothesis counter |
| 92 | Thesis-level ledger | wave-E | portfolio module |
| 93 | Paper-trading stage | wave-E | paper trades envelope + threshold gate |
| 94 | Vertical playbooks | wave-E | playbooks.toml attached at verify |
| 95 | WTP probes | blocked(needs a live verified hit to probe) |
| 96 | Regulatory-dependency flag | wave-E | hypothesis field + consultation join |
| 97 | Idempotency keys on side effects | wave-F | send/review keyed to run id |
| 98 | Dead-man watchdog | wave-A (ops units) | deploy after push |
| 99 | Analyze checkpointing | wave-F | per-event cursor |
| 100 | Clock-skew guard | wave-F | dual-clock compare |
| 101 | Data-quality auto-pause | wave-F | lane skip-ratio guard |
| 102 | Licence register as enable-gate | wave-A (docs/LICENCES.md) + wave-D (config enforcement) |
| 103 | Capacity preflight | wave-F | free-space check |
| 104 | Backup doctrine | wave-A (ops/README) + scripts/backup-snapshot.sh |
| 105 | Adversarial fixture suite | wave-C | red-team gate fixtures |
| 106 | Provenance hashes | wave-C | event snapshot hash on hypothesis |
| 107 | Differential Fake-vs-Relay | wave-C | scripted transport test |
| 108 | Reviewer-the-reviewer | wave-E | outcome-note quality gate |
| 109 | Frozen prompt snapshots | wave-C | prompt text hash in store |
| 110 | Feature-gate network stack | wave-C | `net` feature on scrape |
| 111 | Bounded per-lane item caps | wave-F | backpressure |
| 112 | Allocation audit (dhat) | blocked(after first live run — needs real profile) |
| 113 | Complexity gate in xtask | wave-G |
| 114 | Binary envelope option | blocked(store < 100MB — evidence: measure) |
| 115 | Two-speed build loop | wave-C | make fast |
| 116 | conformance-kit on stores | wave-C | sibling dep if in tree |
| 117 | tape-kit capture/replay | wave-G | sibling dep if in tree |
| 118 | exec-core Driver + LaneInfo | wave-F | LaneInfo registry; Driver only if in-process scheduler |

## Round 1 meta already done in v0

Prompts in-repo (61), `make context` (67), CI reshaping (65), registries
(64), capability dedupe (68), eventgap into estate.yml — done wave-A/F.

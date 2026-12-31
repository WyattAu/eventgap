# Requirements — eventgap

Requirement tags appear in code comments and tests. One tag, one
behavior; tests cite tags.

## Ingest (REQ-EVG-005)

- **REQ-EVG-005** Every ingest adapter is parse-only behind the
  `Fetcher` seam; tests are hermetic (offline fixtures); per-lane
  failures are recorded in the run manifest, never fatal to the run.
  Items merge by external key (idempotent re-runs).

## Domain (REQ-EVG-001..003)

- **REQ-EVG-001** One normalized record (`RawItem`); downstream never
  learns source shapes.
- **REQ-EVG-002** Date handling is total: strict-subset parsers
  return `Option`, never panic; day numbers are `i64` days since
  epoch via `civil-date`.
- **REQ-EVG-003** Clustering is deterministic (stable order, hash
  ids): identical inputs ⇒ identical events.

## Hypotheses and evidence (REQ-EVG-004, REQ-EVG-007)

- **REQ-EVG-004** The gate verifies a hypothesis only with ≥2
  distinct evidence kinds; confidence < 0.4 rejects outright; LLM
  replies violating the schema are errors (fail-closed, never
  guesses).
- **REQ-EVG-007** Cross-verification appends independent evidence:
  Companies House formations by SIC and live tender matches; at most
  one call per lane per hypothesis (politeness).

## Ranking (REQ-EVG-008)

- **REQ-EVG-008** Scores are explainable: factor values and
  contributions are in the output (`Scored.explanation`); weights
  validate (sum 1.0 ± 1e-6); ordering is total (tie-break by key).

## Lifecycle (REQ-EVG-009, REQ-EVG-010)

- **REQ-EVG-009** Every hypothesis carries an expiry (default 21
  days); digests render expiries; expired hypotheses enter the review
  queue.
- **REQ-EVG-010** Outcomes (`hit`/`miss` + notes) are recorded in an
  append-only envelope — the eval corpus for hypothesis prompts;
  unknown keys are reported, not fatal.

## Cross-cutting (REQ-101)

- **REQ-101** Parsing bounds memory (hard length caps) and rejects
  invalid input with `Err`/`None`, never panics (workspace lint
  posture: deny unwrap/expect/panic/slicing in src; test modules
  relax explicitly).

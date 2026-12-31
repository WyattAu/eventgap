# ADR-0010: Evidence gate, expiry, and the outcome loop

## Status

Accepted (2026-12-31)

## Context

LLM-generated opportunity hypotheses confabulate: given a flood, a
model will happily connect it to a fintech opportunity. Raw news is
also the *weakest* signal in the chain (minutes–hours old, high
noise) while hard artifacts (filings, tenders) are the strongest but
slowest. Finally, opportunities rot: a ledger without expiry becomes
a landfill, and without recorded outcomes the hypothesis prompts
never improve.

## Decision

1. **≥2 distinct evidence kinds** (`gate::REQUIRED_KINDS`): two
   articles about one event are one kind; news + formation, news +
   tender, or complaint + tender verify. Independent artifacts only.
2. **Confidence floor** (`gate::MIN_CONFIDENCE = 0.4`): below it, a
   hypothesis is `rejected` regardless of evidence.
3. **Fail-closed LLM seam**: schema-violating replies are
   `Error::Llm`, never guesses. Prompt rules forbid facts absent from
   the coverage.
4. **Expiry on every hypothesis** (default 21 days,
   `hypothesize::DEFAULT_EXPIRY_DAYS`), rendered in digests; expired
   entries enter the review queue (`eventgap review`).
5. **Outcome tracking** (`eventgap outcome`): `hit`/`miss` + notes in
   an append-only envelope — the eval corpus. Hit/miss labels become
   the test set for prompt revisions (same discipline as eval-first
   development).

## Alternatives considered

- *Human-only verification*: rejected — the gate must be mechanical
  to scale and to make misses visible.
- *No expiry*: rejected — observed on similar ledgers elsewhere;
  stale entries crowd out live ones.
- *Trust LLM confidence alone*: rejected — confidence is
  self-reported and uncalibrated; evidence kinds are checkable.

## Consequences

- Verified hypotheses are rarer but auditable: every verification
  names its references.
- The outcome loop is a duty, not a feature: running `eventgap
  review` + recording outcomes is the only path to prompt
  improvement.
- Absence of formations/tenders after an event is logged as a
  barrier flag in the manifest — a fake opportunity or an unsolved
  one; both are signal.

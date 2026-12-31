# ADR-0009: Composition — dogfood the estate, build only the absent

## Status

Accepted (2026-12-31)

## Context

eventgap was specced as "news/OSINT → inefficiency hypotheses →
verified opportunities". A full estate audit (two sweep agents, local
tree + GitHub org + crates.io + services01 + timers) established what
already exists before any code was written. The rule: reuse with
evidence, build only what is absent with evidence, never fork estate
logic.

## Decision

**Reuse** (all verified on crates.io or in-tree):

| Need | Component | Evidence |
|---|---|---|
| estate.data envelope | `estate-data-kit` 0.1 | opphub ADR-0013 (extracted from clawdius-core) |
| HTTP + retries | `fetch-kit` 0.2 (circuit-breaker feature) | alertkit 0.1.0 pins 0.2.1 the same way |
| Telegram delivery | `alertkit` 0.1 + `feedkit` 0.1 | argus platform crates |
| Calendar math | `civil-date` 0.2 | opphub-core depends on it |
| Typed ids | `typedids` 0.1 | opphub ADR-0009 |
| LLM transport | estate `provider-relay` (OpenAI-compatible) | README: key pools, failover, quality routing |
| Complaints lane | `problem-miner` findings index (read, not re-scrape) | `problemminer.findings-index.v1` contract |
| CH credentials | reggap key-file convention | `keys/ch-api-key`, `COMPANIES_HOUSE_API_KEY` |
| Repo shape + CI | `OmniRust-template`, Forgejo kit-fj-v3 tier-b (opphub pattern) | vendored rust-kit.yml, check-kit-sync.sh |

**Build new** (absence evidence: `gh search code` zero hits + tree
grep zero hits across 434 checkouts):

- GDELT 2.0 ingestion (no GDELT anywhere in the estate)
- Companies House filing-diff lane (reggap does bulk/registry-gap
  research, not a daily formation diff)
- Procurement/tender ingestion (Contracts Finder)
- Clustering, hypothesis seam, evidence gate, explainable scoring
  with expiry, outcome tracking

**Not adopted**: `llm-kit` (exists on crates.io but provider-relay is
the estate's routing layer; the relay is a seam we already operate);
firecrawl/exa MCP (not configured in opencode.jsonc — fetch-kit covers
the need); ECC `data-scraper-agent` skill (advice-only, no shipped
machinery).

## Consequences

- One implementation per concern; eventgap adds adapters, not
  infrastructure.
- `demand-arb` can consume `eventgap.scored.v1` downstream (its
  scorer is a pure JSON→verdict oracle).
- If a reused kit nearly fits a new need, extend the kit (upstream PR)
  rather than forking — estate-first rule.

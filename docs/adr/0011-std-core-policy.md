# ADR-0011: eventgap-core is a std crate (template no_std policy not adopted)

## Status

Accepted (2026-12-31)

## Context

`OmniRust-template` ships `eventgap-core` (renamed `omni-core`) as an
L0 crate that is `no_std`-capable via a default-on `std` feature
(ADR-0003). The pipeline's domain core, however, exists to serialize
domain payloads through `serde`/`serde_json` and typed ids
(`typedids` + `uuid`) — exactly the stack the estate's state layer
uses in std crates like `opphub-core`.

## Decision

`eventgap-core` is a plain std crate. The pure logic (parsers,
normalization, model) remains allocation-capped and panic-free per
REQ-101, but no `#![no_std]` cfg-attr or feature gating is kept.

## Consequences

- Honest over aspirational: no fake portability claims.
- Precedent: `opphub-core` (the closest estate analogue) is std too.
- ADR-0003 of this repo remains for the template policy; this ADR
  records the deviation and why.

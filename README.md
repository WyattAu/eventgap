# eventgap

Detect **event-driven business opportunities**: ingest real-world
events (news, OSINT, Companies House formations, procurement notices,
complaints), cluster them, propose inefficiency hypotheses, gate them
on ≥2 independent evidence kinds, rank them explainably, and track
hit/miss outcomes so the hypothesis prompts improve over time.

Part of the [WyattAu estate](https://github.com/WyattAu): built on the
estate kits (`fetch-kit`, `estate-data-kit`, `civil-date`, `typedids`,
`alertkit`/`feedkit` — ADR-0009), gated by the shared tier-b CI matrix
(vendored kit-fj-v3 on Forgejo), persisting state in the estate data
envelope. Sibling of `reggap` (registry-gap analysis) and `opphub`
(education/career opportunities); downstream consumer: `demand-arb`.

## The five-minute tour

```console
$ eventgap scrape --config sources.toml --state-dir ~/.local/share/eventgap
  scrape: 3 lanes ran, 71 items parsed, 71 new, 71 total

$ EVENTGAP_LLM_BASE_URL=http://127.0.0.1:8080/v1 \
  EVENTGAP_LLM_MODEL=gemini-flash \
  eventgap analyze --config sources.toml
  analyze: 12 events, 9 hypotheses proposed, 3 verified

$ eventgap rank --profile profile.toml --top 5
  rank: top 5
   0.71  a1b2c3d4e5f6  generator hire demand unserved after flood
   ...

$ eventgap digest                     # print (Telegram blocks included)
$ eventgap digest --send              # via alertkit (keys/ch-api-key-style key files)
$ eventgap outcome --review review.json
  outcome: 2 applied, 0 unknown keys (2 total outcomes)
$ eventgap review                     # expired hypotheses awaiting review
```

Pipeline contract: `scrape → analyze → rank → digest → outcome`. Each
step persists estate.data envelopes under `<state-dir>/`; re-runs are
idempotent (items merge by external key; hypothesis ids are content
hashes).

## Sources (all evidence-backed lanes)

| Lane | Source | Auth | Evidence kind |
|---|---|---|---|
| `gdelt` | GDELT 2.0 doc API | keyless | news |
| `rss` | RSS 2.0 / Atom | keyless | news |
| `companies_house` | CH advanced-search (formations by SIC) | basic auth (key file) | formation |
| `tenders` | Contracts Finder notices search | keyless | tender |
| `complaints` | problem-miner findings index (dogfooded) | local file | complaint |

The Companies House key follows the reggap convention:
`COMPANIES_HOUSE_API_KEY` env or `~/.config/opencode/keys/ch-api-key`.

## The evidence gate

A hypothesis is only *verified* when it carries **≥2 distinct evidence
kinds** (two articles about the same event are one kind) and
confidence ≥ 0.4. LLM replies that are not schema-valid JSON are hard
errors — never guesses (fail-closed).

## Status

Pre-operational v0.1.0: pipeline, gates, stores, CLI are implemented
and hermetically tested; no live digests have shipped yet, and no
outcomes are recorded. The docs say so rather than implying otherwise.

## Development

```console
$ make ci        # contract + fmt + clippy + nextest + vet (same as CI)
```

Day-to-day commands and gate list: [Makefile](Makefile); architecture
and seams: [ARCHITECTURE.md](ARCHITECTURE.md); requirements:
[REQUIREMENTS.md](REQUIREMENTS.md); decisions: [docs/adr/](docs/adr/).

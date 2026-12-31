# Lane licence register — the enable gate

Rule (REQ-EVG-011): **a lane whose adapter is not registered here
cannot be enabled** — `IngestConfig::parse` rejects enabled lanes with
no licence entry (enforced in code, tested). Statuses: `open` (keyless
/ open licence), `key` (needs a key file), `terms` (ToS-constrained:
disabled by default, operator review before enabling), `closed`
(do not implement).

| Lane | Source | Licence / ToS note | Status |
|---|---|---|---|
| gdelt | GDELT 2.0 doc API | Free, attribution requested; polite rates (≤1 req/s per query) | open |
| rss | public feeds | Per-feed copyright; headlines+links only, no full-text republication | open |
| companies_house | CH API | OGL-lean CH terms; key required; polite rates | key (`keys/ch-api-key`, exists) |
| tenders | Contracts Finder API | OGL; keyless | open |
| complaints | problem-miner findings (local) | N/A — our own data, robots-compliant upstream | open |
| freshrss | our FreshRSS (services01) | N/A — our aggregate; auth header required | key (greader credentials) |
| planning | gov planning data portals | OGL (varies by council; record per-source) | open |
| insolvency | Insolvency Service notices | OGL | open |
| jobs_ojo | OJO/Adzuna open jobs dataset | Open data (value-added via us); API key optional | open |
| grants_ukri | UKRI polls/announcements | OGL | open |
| consultations | gov.uk consultations | OGL | open |
| outages_neso | NESO data portal | OGL | open |
| weather_metoffice | Met Office DataPoint | free key required | key (`keys/metoffice-api` — absent: lane blocked-live) |
| predmark | public prediction-market APIs | read-only polling, ToS-checked per venue | terms |
| gh_surge | GitHub search API | gh token; API ToS | key (gh auth) |
| pricediff | target list only (our picks) | robots.txt per target — problem-miner policy applies | terms |
| landregistry | HM Land Registry price-paid (CC-BY) | OGL/CC-BY; monthly bulk | open |
| tribunals | Employment tribunal decisions | OGL (judiciary) | open |
| awards | Contracts Finder awards | OGL | open |
| patents_epo | EPO OPS | free account required; fair use | key (`keys/epo-ops` — absent: blocked-live) |
| standards_bsi | BSI public draft notices | OGL where public; BSI ToS otherwise | terms |
| charity | Charity Commission register | OGL | open |
| appreviews | Apple/Google store reviews | **ToS-constrained: no automated scraping permitted** — disabled, needs official API or exclusion | terms |
| gkg | GDELT GKG | as gdelt | open |
| ons_births | ONS business demography | OGL | open |
| crowdfunding | platform RSS where offered | per-platform ToS; RSS lanes only where platform publishes | terms |
| fca_warnings | FCA warning list register | OGL | open |
| hse_ea | HSE/EA incident registers | OGL | open |

Evidence rule: statuses above cite the source's published terms. A
`key` lane is implemented + tested against fixtures but refuses at
run time until its key file exists. A `terms` lane additionally
refuses until an explicit operator override flag is recorded in
state (audit trail).

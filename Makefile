# Thin wrapper over scripts/ and cargo — the same verbs everywhere. CI runs
# these same commands via the estate reusable workflow (tier a).

.PHONY: bench bench-update repro build test lint fmt fmt-check coverage mutants vet semver docs contract ci clean miri compile-budget complexity fast

build:
	cargo build --workspace --all-features --locked

test:
	cargo nextest run --workspace --all-features --locked

lint:
	cargo clippy --workspace --all-features --locked -- -D warnings

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all --check

coverage:
	./scripts/coverage.sh

mutants:
	./scripts/mutants.sh

vet:
	cargo vet check

semver:
	./scripts/semver-check.sh

docs:
	cargo doc --workspace --no-deps --all-features

contract:
	./scripts/check-contract.sh

## What CI gates before merge (mirror of .github/workflows/ci.yml):
ci: contract fmt-check lint test vet

## Fast iteration loop (WORK-PROGRAM #115): skips contract+vet —
## run `make ci` before every push.
fast:
	cargo fmt --all
	cargo clippy --workspace --all-features -j4 -- -D warnings
	cargo nextest run --workspace --all-features -j4 --no-fail-fast

repro:
	./scripts/repro-check.sh

bench:
	./scripts/bench-budget.sh

bench-update:
	./scripts/bench-budget.sh --update

clean:
	cargo clean

## Bounded repo brief for agent sessions (WORK-PROGRAM #67):
context:
	@echo "# eventgap context brief"; echo "state: see /home/wyatt/.local/share/fleet/ledgers/estate-opportunity-pipeline.md"; echo "pipeline: scrape->analyze->rank->digest->outcome (make ci gates)"; echo "seams: Fetcher (eventgap-scrape::transport), Hypothesizer (eventgap-analyze::hypothesize)"; echo "docs: README ARCHITECTURE REQUIREMENTS docs/LICENCES.md docs/WORK-PROGRAM.md"

## Complexity budget gate (WORK-PROGRAM #113) — advisory, not in ci.
complexity:
	./scripts/complexity.sh

## Miri on hosting01 (WORK-PROGRAM #44) — never on the workstation.
miri:
	./scripts/miri.sh

## Compile-time budget (WORK-PROGRAM #53): over 300s → offload make ci.
compile-budget:
	./scripts/compile-budget.sh

# Developer shortcuts. See AGENTS.md for details.
.PHONY: fmt lint test test-db e2e build openapi docker up down bench py-test

fmt:
	cargo fmt --all

lint:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings

test:
	cargo test --workspace

# Requires COGNIVEX_TEST_DATABASE_URL pointing at a NON-superuser role.
test-db:
	cargo test -p cognivex-tests -- --include-ignored

build:
	cargo build --release -p cognivex-server -p cognivex-cli -p cognivex-mcp

e2e:
	cargo build -p cognivex-server -p cognivex-cli -p cognivex-mcp
	bash scripts/e2e.sh

openapi:
	cargo run -q -p cognivex-server -- openapi > docs/api/openapi.json

py-test:
	python3 -m unittest discover -s sdk/python/tests -v

docker:
	docker build -t cognivex:local .

up:
	docker compose up -d --build

down:
	docker compose down

bench:
	python3 benchmarks/run_bench.py --records 10000 --dim 384 --queries 200 --k 10 --out benchmarks/results/local.json

.PHONY: up down test-unit test-web test-integration test-stress test-e2e test-all lint

DATABASE_URL ?= postgres://yardgrid:yardgrid_dev@127.0.0.1:5437/yardgrid

up:
	docker compose up -d --build

down:
	docker compose down -v

lint:
	cd apps/api && cargo clippy --all-targets -- -D warnings
	cd apps/web && npm run typecheck

test-unit:
	cd apps/api && cargo test --lib

test-web:
	cd apps/web && npm test && npm run build

test-integration:
	cd apps/api && DATABASE_URL=$(DATABASE_URL) cargo test --test integration -- --test-threads=1

test-stress:
	cd apps/api && DATABASE_URL=$(DATABASE_URL) cargo test --test stress -- --test-threads=1

test-e2e:
	cd apps/web && npm run test:e2e

test-all: test-unit test-web test-integration test-stress test-e2e

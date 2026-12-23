# YardGrid v2.0

**Container Yard Terminal Operating System (TOS) — Rust (Axum 0.8 + SQLx 0.8) + PostgreSQL 16 + Interactive High-DPI 2D Yard Canvas, Advisory-Locked Crane Rehandling, Overnight Pre-Marshaling & Cold-Chain Telemetry.**

YardGrid models physical maritime container terminals across `Block – Bay – Row – Tier` coordinates, enforcing real stacking physics (20ft/40ft corner-casting lock, `+6t` weight stability guard, Reefer power plug zones, IMO Hazmat segregation), serializing concurrent terminal operations under PostgreSQL `pg_advisory_xact_lock`, planning zero-inversion overnight RTG housekeeping moves, enforcing Customs Holds, monitoring Reefer thermal excursions, and broadcasting live terminal updates over Axum SSE.

---

## Key Engineering Highlights (v2.0)

- **Rust Optimization & Compliance Engine (`apps/api/src/engine/`):**
  - **ISO 6346 Validator (`iso6346.rs`):** Official maritime character-weight and powers-of-2 modulo-11 check-digit validator (`rem == 10 → 0`) and unique serial generator.
  - **EDT Grounding Optimizer & Manual Relocate (`optimizer.rs`):** Scores candidate slots to stack earlier-pickup containers atop later-pickup bases (`0` future rehandles), enforces top-of-stack legality for manual RTG crane moves, and computes minimal-travel top-down rehandling sequences for buried Tier 1–3 extractions.
  - **Overnight RTG Pre-Marshaling / Housekeeping (`housekeeping.rs`):** Detects inverted EDT stacks and computes minimal same-block crane relocations that monotonically eliminate future rehandles without creating secondary inversions or touching Customs-held containers.
  - **Cold-Chain Reefer Telemetry (`reefer.rs`):** Evaluates setpoint vs actual temperatures (`>2.0°C` WARNING, `>4.0°C` or shore power loss CRITICAL) and pushes live `REEFER_ALERT` events to all connected consoles.
  - **Tiered DEM/DET Billing (`demdet.rs`):** Progressive post-free-day demurrage tiers (20ft/40ft, Dry/Reefer/Hazmat `1.35x` surcharge), Reefer plug-in electricity (`$45/day`), RTG gate lift fees, and crane rehandling shift charges (`$25/shift`).
  - **RFC 4180 CSV Exports (`csv_export.rs`):** Exports active Customs Manifests and RTG Movement Ledgers with spreadsheet formula-injection neutralization.
- **Zero-Race Advisory-Locked ACID Transactions (`handlers.rs`):** Every yard mutation (`gate-in`, `relocate`, `gate-out`, `hold`, `housekeeping/execute`) executes inside a single SQLx transaction guarded by `pg_advisory_xact_lock` + PostgreSQL partial unique indexes (`uq_active_yard_slot`, `uq_active_container_no`). See [ADR-001](docs/adr/001-advisory-lock-yard-serialization.md).
- **Pure-Rust Auth & 3-Tier Terminal RBAC (`auth.rs`):** Salted PBKDF2-HMAC-SHA256 password verification and HS256 JWTs enforcing `VIEWER` < `CRANE_OPERATOR` < `YARD_PLANNER` (including `?token=` SSE authentication) with full Planner Governance Audit Trail.
- **Real-Time Multi-Tab Sync (`GET /v1/events/stream`):** Axum Server-Sent Events backed by `tokio::sync::broadcast` keep multiple dispatcher consoles synchronized live.
- **React 19 + High-DPI 2D HTML5 Canvas Console (`apps/web/`):** Interactive 2D yard heatmap (stack heat, Overdue dots, Customs Hold badges, Reefer Alert indicators, golden search highlights), Bay Cross-Section Elevation, Housekeeping Pre-Marshaling tab, Reefer Telemetry Monitor, and Audit/CSV Archive.

---

## Architecture

```mermaid
flowchart LR
    Web["React 19 + High-DPI 2D Canvas<br/>(4 Tabs · AuthGate · LIVE SSE)"] -->|"REST + Bearer JWT"| API["Rust + Axum 0.8<br/>(Advisory Lock · Engines · Broadcast SSE)"]
    Web <-->|"EventSource SSE"| API
    API -->|"pg_advisory_xact_lock + SQLx<br/>Partial Unique Active Indexes"| PG[("PostgreSQL 16")]
```

- [docs/architecture.md](docs/architecture.md)
- [docs/adr/001-advisory-lock-yard-serialization.md](docs/adr/001-advisory-lock-yard-serialization.md)
- [docs/adr/002-pre-marshaling-housekeeping-heuristic.md](docs/adr/002-pre-marshaling-housekeeping-heuristic.md)

---

## Quickstart & Demo Accounts

```bash
cp .env.example .env
docker compose up -d --build
```

- **Terminal Console (Web):** http://localhost:5175
- **Rust Axum API & Health:** http://localhost:8082/health

Auto-seeds **Hai Phong ICD** (3 blocks, 208 slot capacity, 28 ISO-6346 containers stacked up to 4 tiers deep, inverted EDT stacks, an active Block C Customs Hold, and Block B Reefer telemetry):

| Role | Email | Password | Capabilities |
|---|---|---|---|
| `YARD_PLANNER` | `planner@haiphong-icd.vn` | `Planner@2026` | Full TOS access, Customs Holds, Housekeeping execution, Audit Trail |
| `CRANE_OPERATOR` | `crane@haiphong-icd.vn` | `Crane@2026` | Gate-In, Manual RTG Relocate, Atomic Gate-Out, Reefer Telemetry |
| `VIEWER` | `customs@haiphong-icd.vn` | `Viewer@2026` | Read-only 2D Map, Bay Elevation, DEM/DET quotes, CSV Exports, LIVE SSE |

---

## 5-Layer Verified Test Suite

| Layer | Suite & Tooling | Verified Result |
|---|---|---|
| **Layer 1: Unit & Static Lint** | `cargo test --lib` + `cargo clippy --all-targets -- -D warnings` | **26/26 passed** (`0.96s`) · **0 clippy warnings** |
| **Layer 2: Frontend Component** | Vitest + React Testing Library + `happy-dom` + `tsc --noEmit && vite build` | **4 files / 7 tests passed** (`1.44s`) · Clean production build (`85.36 kB` gzip) |
| **Layer 3: Real Postgres 16 Integration** | `cargo test --test integration -- --test-threads=1` | **5/5 passed** (`7.92s`) — RBAC matrix, ISO 6346, Manual Relocate, Hold `423` -> Atomic 3-shift Gate-Out, Reefer Alert, Housekeeping, CSV, live TCP SSE |
| **Layer 4: Concurrency Race & Stress** | `cargo test --test stress -- --test-threads=1` | **2/2 passed** (`4.87s`) — 16-way parallel Gate-In storm (`16/16 201`, 16 unique slots, `0` 500s) + 10-way buried Tier-1 Gate-Out race (exact `1` winner, `9` `409 Conflict`) |
| **Layer 5: Real Browser Full-Stack E2E** | Playwright Chromium (`apps/web/tests/yardgrid.e2e.ts`) vs real Postgres + Rust API + Vite Preview | **3/3 journeys passed** (`6.5s`) — Viewer RBAC -> Planner LIVE SSE, Gate-In -> Search -> Hold Block/Release -> Buried Gate-Out, Reefer Alert -> Housekeeping -> Audit Trail |

Run locally via `Makefile`:

```bash
make up
make test-all
make down
```

---

## Tech Stack

| Layer | Technology |
|---|---|
| Backend & Algorithms | Rust (Edition 2021), Axum 0.8, Tokio, SQLx 0.8, PBKDF2/HMAC-SHA256, SSE |
| Frontend & Graphics | React 19, Vite 6, TypeScript, Tailwind CSS v4, HTML5 2D Canvas |
| Database & Testing | PostgreSQL 16, Vitest, React Testing Library, Playwright Chromium, GitHub Actions CI |

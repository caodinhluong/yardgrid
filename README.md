# YardGrid

**Container Yard Management System (YMS) — Rust (Axum + SQLx) + PostgreSQL + Interactive 2D Yard Map, RTG Crane Rehandling Optimizer & DEM/DET Billing Engine.**

YardGrid models physical maritime container terminals across `Block – Bay – Row – Tier` coordinates, enforcing real stacking physics (20ft/40ft size compatibility, weight stability, Reefer power plug zones, IMO Hazmat segregation), recommending zero-rehandling grounding slots via an Expected Departure Time (EDT) heuristic, planning top-down RTG crane shifting sequences for buried containers, and computing progressive DEM/DET storage invoices in USD.

---

## Key Engineering Highlights

- **Rust 1.84 Optimization Engine (`apps/api/src/engine/`):**
  - **ISO 6346 Check-Digit Validator (`iso6346.rs`):** Implements the official maritime character-weight & powers-of-2 modulo-11 container number validator and generator.
  - **EDT Grounding Slot Optimizer (`optimizer.rs`):** Enforces gravity/support, size matching (20ft vs 40ft), weight delta guards (`<= +6t` over supporting unit), Reefer plug availability, and IMO Hazmat segregation while scoring slots to place earlier-pickup containers atop later-pickup bases.
  - **Top-Down Crane Rehandling Planner (`optimizer.rs`):** Computes minimal-distance RTG crane relocation moves inside the same bay/block to extract buried containers on Tier 1–3, simulating virtual stack heights across sequential shifts.
  - **Tiered DEM/DET Billing Engine (`demdet.rs`):** Computes progressive post-free-day demurrage tiers, Reefer live electricity monitoring surcharges (`$45/day`), RTG gate lift fees, and extra rehandling crane move charges (`$25/shift`).
- **Transactional Slot Integrity (PostgreSQL + SQLx):** Partial unique index `UNIQUE (block_code, bay, row_num, tier) WHERE status = 'IN_YARD'` guarantees concurrent operations cannot double-stack into one coordinate; Gate-Out executes all rehandling shifts, status updates, and immutable `yard_movements` audit entries in a single transaction.
- **High-DPI 2D HTML5 Canvas Yard Map + Bay Cross-Section Elevator:** Top-down heatmap of Blocks A (Dry), B (Reefer `-18°C`), and C (IMO Hazmat) synchronized with a vertical `Row × Tier 1–4` crane view highlighting overdue demurrage stacks and recommended grounding slots.

---

## Architecture

```mermaid
flowchart LR
    Web["React 19 + High-DPI 2D Canvas<br/>(Yard Map + Bay Tier Elevator)"] -->|"REST API"| API["Rust 1.84 + Axum 0.8<br/>(ISO 6346 + EDT Optimizer + DEM/DET)"]
    API -->|"Atomic SQLx Transactions<br/>Partial Unique Active Slot Index"| PG[("PostgreSQL 16")]
```

Detailed engineering notes live in [docs/architecture.md](docs/architecture.md).

---

## Quickstart (1 Command)

```bash
cp .env.example .env
docker compose up --build
```

- **2D Yard Map & RTG Crane Dashboard:** http://localhost:5175
- **Rust Axum API & Health:** http://localhost:8082/health

Auto-seeds **Hai Phong ICD Terminal** (3 blocks, 28 ISO-6346 containers stacked up to 4 tiers deep, including buried overdue Tier-1 containers ready for live rehandling & DEM/DET Gate-Out).

---

## Testing & Verification

```bash
# Rust unit tests (ISO 6346 check digits, stacking physics, EDT optimizer, rehandling planner, DEM/DET tiers)
docker run --rm -v $(pwd)/apps/api:/src -w /src rust:1-slim-bookworm cargo test

# React 19 TypeScript typecheck & build
cd apps/web && npm install && npm run typecheck && npm run build
```

---

## Tech Stack

| Layer | Technology |
|---|---|
| Backend & Algorithms | Rust 1.84, Axum 0.8, Tokio, SQLx 0.8, Serde, Tower-HTTP |
| Frontend & Graphics | React 19, Vite 6, TypeScript, Tailwind CSS v4, HTML5 2D Canvas |
| Database & Infra | PostgreSQL 16, Docker Compose, GitHub Actions CI |

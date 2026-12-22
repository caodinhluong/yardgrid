# YardGrid Architecture & Domain ADRs

---

## ADR-01: Rust Axum Backend + Physical Slot Uniqueness at the Database Layer

**Context:** Yard optimization scans all `(block × bay × row)` candidate stacks on every gate-in and rehandling step, while concurrent crane instructions must never assign two active containers to the same physical coordinate.

**Decision:**
- Implement the stacking legality verifier, EDT slot heuristic, rehandling move planner, ISO 6346 validator, and DEM/DET calculator in strongly typed **Rust 1.84** (`apps/api/src/engine/`).
- Enforce physical coordinate exclusivity directly in PostgreSQL via a partial unique index:
  ```sql
  CREATE UNIQUE INDEX uq_active_yard_slot
  ON containers (block_code, bay, row_num, tier)
  WHERE status = 'IN_YARD';
  ```
- Wrap multi-step crane rehandling (`SHIFT` × N + `GATE_OUT`) inside a single `sqlx::Transaction` so partial failures roll back cleanly.

---

## ADR-02: Expected Departure Time (EDT) Stacking Heuristic & Minimal-Travel Rehandling

**Context:** Every unplanned container rehandling lift costs ~$25 in RTG crane time and slows truck turnaround at port gates.

**Decision:**
- Reward stacking incoming containers with `expected_pickup_days <= min(stack.expected_pickup_days)` (+24 pts) and penalize blocking earlier-departing units (-28 pts per blocked container).
- When extracting a buried container, sort blockers top-down (`tier DESC`) and minimize `block_penalty + bay_distance * 4 + row_distance + edt_penalty` so the RTG crane relocates blockers within the same bay whenever legal capacity exists.

# ADR-001: Transaction-Scoped Advisory Lock Serialization for Yard Mutations

## Status
Accepted (v2.0.0)

## Context
In YardGrid v1.0, `gate_in` and `execute_gate_out` loaded the active `IN_YARD` yard snapshot and computed either the optimal grounding slot or the multi-step RTG rehandling sequence **before** starting the PostgreSQL transaction. Under concurrent terminal traffic (multiple gate clerks or RTG dispatchers operating simultaneously), two requests could observe the same free top-of-stack coordinate `(block, bay, row, tier)` and attempt to write into it, causing raw PostgreSQL unique-index violations (`500 Internal Server Error`) on `uq_active_yard_slot` or partial shift conflicts.

Row-level `SELECT ... FOR UPDATE` on existing containers alone is insufficient because Gate-In inserts into **empty** coordinates (phantom rows that do not yet exist in `containers`), and multi-step rehandling shifts read/write across multiple bays simultaneously.

## Decision
Every physically mutating yard endpoint (`gate_in`, `relocate_container`, `execute_gate_out`, `set_container_hold`, and `execute_housekeeping`) acquires a single PostgreSQL transaction-scoped advisory lock immediately after `BEGIN`:

```sql
SELECT pg_advisory_xact_lock(7927347101);
```

All subsequent reads (`load_blocks`, `load_in_yard`, `load_container_by_id`), physical stacking validations, rehandling move plans, `containers` writes, `yard_movements` inserts, and `audit_logs` inserts execute on the **same transaction connection** (`&mut *tx`). The advisory lock is released automatically upon `COMMIT` or `ROLLBACK`.

## Consequences
- **Zero slot races & zero 500s**: Verified by Layer 4 Stress Tests — 16 simultaneous Gate-In requests serialize cleanly into 16 distinct legal coordinates (`16/16 201 Created`), and 10 simultaneous buried Tier-1 Gate-Out requests yield exact `1` winner (`200 OK`) and `9` deterministic `409 Conflict` responses.
- **No deadlocks**: A single canonical terminal lock eliminates lock-ordering deadlocks between multi-bay rehandling moves.
- **Throughput trade-off**: Physical RTG crane operations at an ICD occur at tens of operations per minute, whereas an in-memory Rust optimization + SQLx transaction takes ~3–10 ms — giving >100 ops/sec serialized capacity per terminal with full ACID safety.

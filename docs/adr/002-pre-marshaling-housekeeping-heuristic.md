# ADR-002: Zero-Inversion Overnight RTG Pre-Marshaling Heuristic

## Status
Accepted (v2.0.0)

## Context
During daytime port peaks, import containers arrive faster than dispatchers can avoid stacking later-departing containers on top of urgent pickups (creating **EDT inversions**). Each inversion guarantees expensive daytime crane rehandles ($25/shift + truck turnaround delay) when drayage trucks arrive for the buried container.

Real ICD terminals run overnight **Yard Housekeeping (Pre-Marshaling)** windows using idle RTG cranes to defragment inverted stacks before morning gate opening.

## Decision
Implemented `engine::housekeeping::plan_housekeeping_moves()` as a deterministic greedy heuristic:

1. **Inversion Metric**: For each sorted stack `(block, bay, row)` from Tier 1..N, count all pairs `(i < j)` where `stack[j].expected_pickup_days > stack[i].expected_pickup_days`.
2. **Customs Seal Safety Invariant**: Never relocate a container with `on_hold == true` during automated housekeeping.
3. **Priority Order**: Prioritize stacks with the earliest buried `expected_pickup_days` first (deterministic tie-break on `(block, bay, row)`).
4. **Zero-New-Inversion Destination Filter**: Relocate the top container only to a **same-block** legal slot (`check_stack_legality`) where `dest_stack` contains **zero** containers departing earlier than the relocated container.
5. **RTG Travel Cost Objective**: Minimize `bay_distance * 4 + row_distance + dest_tier - compact_stack_bonus`, avoiding cross-block drayage.

## Consequences
- Every planned housekeeping sequence monotonically reduces total inversion pairs and never creates secondary inversions.
- Customs-held containers stay untouched in situ until explicitly released by a `YARD_PLANNER`.
- Execution runs inside the `pg_advisory_xact_lock` transaction (ADR-001) so live crane shifts and overnight housekeeping never collide.

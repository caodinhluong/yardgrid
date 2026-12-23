use std::collections::HashMap;

use crate::{
    engine::optimizer::{build_stacks, check_stack_legality},
    models::{ContainerRecord, HousekeepingPlan, InvertedStackInfo, RehandlingMove, YardBlock, YardSlot},
};

/// Counts the number of EDT inversion pairs inside a single sorted stack (Tier 1..N).
/// An inversion occurs whenever a container at a higher tier has a LATER expected pickup day
/// than a container strictly underneath it — guaranteeing a future crane rehandle.
pub fn count_stack_inversions(stack: &[ContainerRecord]) -> usize {
    let mut pairs = 0usize;
    for i in 0..stack.len() {
        for j in (i + 1)..stack.len() {
            if stack[j].expected_pickup_days > stack[i].expected_pickup_days {
                pairs += 1;
            }
        }
    }
    pairs
}

/// Scans all active stacks deterministically and summarizes every stack containing EDT inversions.
pub fn detect_inverted_stacks(in_yard: &[ContainerRecord]) -> Vec<InvertedStackInfo> {
    let stacks = build_stacks(in_yard);
    let mut keys: Vec<(String, i32, i32)> = stacks.keys().cloned().collect();
    keys.sort();

    let mut result = Vec::new();
    for key in keys {
        let stack = &stacks[&key];
        let pairs = count_stack_inversions(stack);
        if pairs == 0 || stack.len() < 2 {
            continue;
        }
        let top = stack.last().unwrap();
        let earliest = stack
            .iter()
            .take(stack.len() - 1)
            .min_by_key(|c| c.expected_pickup_days)
            .unwrap();
        result.push(InvertedStackInfo {
            block_code: key.0.clone(),
            bay: key.1,
            row_num: key.2,
            stack_code: format!("{}-{:02}-{:02}", key.0, key.1, key.2),
            inversion_pairs: pairs,
            earliest_buried_no: earliest.container_no.clone(),
            earliest_pickup_days: earliest.expected_pickup_days,
            top_container_no: top.container_no.clone(),
            top_pickup_days: top.expected_pickup_days,
        });
    }
    result
}

/// Overnight RTG Yard Housekeeping / Pre-Marshaling Optimizer:
/// Iteratively peels top containers off inverted stacks (never moving containers locked by a Customs Hold!)
/// and relocates them into same-block legal slots where placing them introduces ZERO new EDT inversions.
pub fn plan_housekeeping_moves(
    blocks: &[YardBlock],
    in_yard: &[ContainerRecord],
    max_moves: usize,
) -> HousekeepingPlan {
    let initial_inverted = detect_inverted_stacks(in_yard);
    let initial_pairs: usize = initial_inverted.iter().map(|s| s.inversion_pairs).sum();

    let mut stacks = build_stacks(in_yard);
    let block_map: HashMap<&str, &YardBlock> =
        blocks.iter().map(|b| (b.code.as_str(), b)).collect();
    let mut moves: Vec<RehandlingMove> = Vec::new();

    for _ in 0..max_moves {
        // Find candidate inverted stack whose top container is movable (not on Customs Hold)
        let mut candidates: Vec<((String, i32, i32), i32, usize)> = Vec::new();
        for (key, stack) in &stacks {
            let pairs = count_stack_inversions(stack);
            if pairs == 0 || stack.len() < 2 {
                continue;
            }
            let top = stack.last().unwrap();
            if top.on_hold {
                continue;
            }
            let min_below = stack
                .iter()
                .take(stack.len() - 1)
                .map(|c| c.expected_pickup_days)
                .min()
                .unwrap_or(99);
            candidates.push((key.clone(), min_below, pairs));
        }
        // Prioritize most urgent buried pickup day first, deterministic tie-break on stack key
        candidates.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

        let mut executed_step = false;

        for (src_key, _, _) in candidates {
            let Some(block) = block_map.get(src_key.0.as_str()).copied() else {
                continue;
            };
            let top = match stacks.get(&src_key).and_then(|s| s.last()).cloned() {
                Some(c) => c,
                None => continue,
            };

            // Search same-block destination stack creating ZERO new inversions
            let mut best_dest: Option<(f64, YardSlot)> = None;
            for bay in 1..=block.bays {
                for row in 1..=block.rows {
                    if bay == src_key.1 && row == src_key.2 {
                        continue;
                    }
                    let dest_key = (block.code.clone(), bay, row);
                    let dest_stack = stacks.get(&dest_key).map(|v| v.as_slice()).unwrap_or(&[]);

                    // Must not create a new inversion on destination stack!
                    let creates_inversion = dest_stack
                        .iter()
                        .any(|c| c.expected_pickup_days < top.expected_pickup_days);
                    if creates_inversion {
                        continue;
                    }

                    let Ok(dest_tier) = check_stack_legality(
                        block,
                        dest_stack,
                        top.size_ft,
                        &top.cargo_type,
                        top.weight_tons,
                    ) else {
                        continue;
                    };

                    // Prefer stacking onto compatible later-pickup containers (compact yard), else nearest open ground
                    let bay_dist = (bay - src_key.1).abs() as f64 * 4.0;
                    let row_dist = (row - src_key.2).abs() as f64 * 1.0;
                    let stack_bonus = if !dest_stack.is_empty() { -3.0 } else { 0.0 };
                    let cost = bay_dist + row_dist + (dest_tier as f64) + stack_bonus;

                    let slot = YardSlot {
                        block_code: block.code.clone(),
                        bay,
                        row_num: row,
                        tier: dest_tier,
                    };
                    if best_dest.as_ref().map(|(c, _)| cost < *c).unwrap_or(true) {
                        best_dest = Some((cost, slot));
                    }
                }
            }

            if let Some((_, to_slot)) = best_dest {
                let from_slot = YardSlot {
                    block_code: src_key.0.clone(),
                    bay: src_key.1,
                    row_num: src_key.2,
                    tier: top.tier.unwrap_or(1),
                };

                // Apply virtual move
                if let Some(src) = stacks.get_mut(&src_key) {
                    src.pop();
                }
                let mut moved = top.clone();
                moved.block_code = Some(to_slot.block_code.clone());
                moved.bay = Some(to_slot.bay);
                moved.row_num = Some(to_slot.row_num);
                moved.tier = Some(to_slot.tier);
                stacks
                    .entry((to_slot.block_code.clone(), to_slot.bay, to_slot.row_num))
                    .or_default()
                    .push(moved);

                moves.push(RehandlingMove {
                    step: moves.len() + 1,
                    container_id: top.id,
                    container_no: top.container_no,
                    from_code: from_slot.format_code(),
                    to_code: to_slot.format_code(),
                    from_slot,
                    to_slot,
                });
                executed_step = true;
                break;
            }
        }

        if !executed_step {
            break;
        }
    }

    let remaining_pairs: usize = stacks.values().map(|s| count_stack_inversions(s)).sum();
    let rehandles_prevented = initial_pairs.saturating_sub(remaining_pairs);

    HousekeepingPlan {
        inverted_stack_count: initial_inverted.len(),
        total_inversion_pairs: initial_pairs,
        rehandles_prevented,
        inverted_stacks: initial_inverted,
        moves,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::optimizer::test_helpers::{mk_block, mk_container};

    #[test]
    fn clean_edt_ordered_yard_requires_zero_housekeeping_moves() {
        let blocks = vec![mk_block("A", 3, 3, 4, false, false)];
        // Tier 1 departs in 8d, Tier 2 departs in 4d, Tier 3 departs in 1d -> ZERO inversions!
        let yard = vec![
            mk_container("MSKU1000001", 40, "DRY", 25.0, 8, ("A", 1, 1, 1)),
            mk_container("MSCU2000002", 40, "DRY", 21.0, 4, ("A", 1, 1, 2)),
            mk_container("CMAU3000003", 40, "DRY", 17.0, 1, ("A", 1, 1, 3)),
        ];

        let plan = plan_housekeeping_moves(&blocks, &yard, 20);
        assert_eq!(plan.inverted_stack_count, 0);
        assert_eq!(plan.total_inversion_pairs, 0);
        assert_eq!(plan.moves.len(), 0);
    }

    #[test]
    fn housekeeping_eliminates_inverted_edt_stack_without_creating_new_inversions() {
        let blocks = vec![mk_block("A", 3, 3, 4, false, false)];
        // Inverted stack: Tier 1 leaves in 1 day, Tier 2 in 5 days, Tier 3 in 7 days (3 inversion pairs!)
        let yard = vec![
            mk_container("MSKU1000001", 40, "DRY", 24.0, 1, ("A", 1, 1, 1)),
            mk_container("MSCU2000002", 40, "DRY", 20.0, 5, ("A", 1, 1, 2)),
            mk_container("CMAU3000003", 40, "DRY", 17.0, 7, ("A", 1, 1, 3)),
        ];

        let plan = plan_housekeeping_moves(&blocks, &yard, 20);
        assert_eq!(plan.inverted_stack_count, 1);
        assert_eq!(plan.total_inversion_pairs, 3);
        assert_eq!(plan.rehandles_prevented, 3);
        assert_eq!(plan.moves.len(), 2);
        // Must peel top Tier 3 first, then Tier 2!
        assert_eq!(plan.moves[0].container_no, "CMAU3000003");
        assert_eq!(plan.moves[1].container_no, "MSCU2000002");
    }

    #[test]
    fn housekeeping_respects_customs_hold_and_never_moves_locked_top_container() {
        let blocks = vec![mk_block("A", 3, 3, 4, false, false)];
        let bottom = mk_container("MSKU1000001", 40, "DRY", 24.0, 1, ("A", 1, 1, 1));
        let mut held_top = mk_container("MSCU2000002", 40, "DRY", 20.0, 6, ("A", 1, 1, 2));
        held_top.on_hold = true;
        held_top.hold_reason = Some("Customs Seal Lock".to_string());

        let plan = plan_housekeeping_moves(&blocks, &[bottom, held_top], 20);
        assert_eq!(plan.inverted_stack_count, 1);
        assert_eq!(plan.moves.len(), 0, "must not relocate a customs-held container");
    }

    #[test]
    fn prioritizes_most_urgent_buried_stack_across_multiple_bays() {
        let blocks = vec![mk_block("A", 3, 3, 4, false, false)];
        let yard = vec![
            // Bay 1: buried leaves in 3 days
            mk_container("MSKU1000001", 40, "DRY", 24.0, 3, ("A", 1, 1, 1)),
            mk_container("MSCU2000002", 40, "DRY", 20.0, 7, ("A", 1, 1, 2)),
            // Bay 2: buried leaves in 1 day (MORE URGENT!)
            mk_container("CMAU3000003", 40, "DRY", 25.0, 1, ("A", 2, 1, 1)),
            mk_container("COSU4000004", 40, "DRY", 19.0, 6, ("A", 2, 1, 2)),
        ];

        let plan = plan_housekeeping_moves(&blocks, &yard, 1);
        assert_eq!(plan.inverted_stack_count, 2);
        assert_eq!(plan.moves.len(), 1);
        assert_eq!(plan.moves[0].container_no, "COSU4000004");
    }
}

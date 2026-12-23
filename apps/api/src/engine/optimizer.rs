use std::collections::HashMap;

use crate::models::{ContainerRecord, RehandlingMove, SlotRecommendation, YardBlock, YardSlot};

/// Builds a map of (block_code, bay, row_num) -> sorted stack of containers from tier 1..max_tier
pub(crate) fn build_stacks(
    in_yard: &[ContainerRecord],
) -> HashMap<(String, i32, i32), Vec<ContainerRecord>> {
    let mut stacks: HashMap<(String, i32, i32), Vec<ContainerRecord>> = HashMap::new();
    for c in in_yard {
        if c.status != "IN_YARD" {
            continue;
        }
        if let (Some(b), Some(bay), Some(row), Some(_)) =
            (&c.block_code, c.bay, c.row_num, c.tier)
        {
            stacks
                .entry((b.clone(), bay, row))
                .or_default()
                .push(c.clone());
        }
    }
    for stack in stacks.values_mut() {
        stack.sort_by_key(|c| c.tier.unwrap_or(0));
    }
    stacks
}

/// Validates physical maritime stacking rules for placing an incoming container on top of `stack`.
pub fn check_stack_legality(
    block: &YardBlock,
    stack: &[ContainerRecord],
    size_ft: i32,
    cargo_type: &str,
    weight_tons: f64,
) -> Result<i32, String> {
    let next_tier = (stack.len() as i32) + 1;
    if next_tier > block.max_tiers {
        return Err(format!("Stack already at max height ({})", block.max_tiers));
    }
    if cargo_type.eq_ignore_ascii_case("REEFER") && !block.has_reefer_plugs {
        return Err(format!("Block {} lacks reefer power plugs", block.code));
    }
    if cargo_type.eq_ignore_ascii_case("HAZMAT") && !block.allow_hazmat {
        return Err(format!("Block {} is not certified for IMO Hazmat", block.code));
    }
    if let Some(below) = stack.last() {
        if below.size_ft != size_ft {
            return Err(format!(
                "Size mismatch: cannot stack {}ft container onto {}ft base",
                size_ft, below.size_ft
            ));
        }
        // Weight stability guard: reject placing a container > 6 tons heavier than the one below
        if weight_tons > below.weight_tons + 6.0 {
            return Err(format!(
                "Weight stability violation: {:.1}t exceeds support container {:.1}t by >6t",
                weight_tons, below.weight_tons
            ));
        }
        // IMO segregation: never mix HAZMAT directly with REEFER
        let mixes_haz_reefer = (cargo_type.eq_ignore_ascii_case("HAZMAT")
            && below.cargo_type.eq_ignore_ascii_case("REEFER"))
            || (cargo_type.eq_ignore_ascii_case("REEFER")
                && below.cargo_type.eq_ignore_ascii_case("HAZMAT"));
        if mixes_haz_reefer {
            return Err("IMO Segregation: cannot stack HAZMAT and REEFER together".to_string());
        }
    }
    Ok(next_tier)
}

/// Validates a manual RTG crane relocation of a single container to `(dest_block, dest_bay, dest_row)`.
/// Enforces:
/// 1. Container must be IN_YARD with active coordinates.
/// 2. Container MUST be the top tier of its current stack (cannot teleport buried containers).
/// 3. Destination stack must be distinct, in bounds, and satisfy all physical stacking constraints.
pub fn validate_manual_relocate(
    blocks: &[YardBlock],
    in_yard: &[ContainerRecord],
    target: &ContainerRecord,
    dest_block_code: &str,
    dest_bay: i32,
    dest_row: i32,
) -> Result<YardSlot, String> {
    if target.status != "IN_YARD" {
        return Err("Container is not currently IN_YARD".to_string());
    }
    let (Some(cur_block), Some(cur_bay), Some(cur_row), Some(cur_tier)) =
        (&target.block_code, target.bay, target.row_num, target.tier)
    else {
        return Err("Container has no active yard coordinates".to_string());
    };

    if cur_block.eq_ignore_ascii_case(dest_block_code)
        && cur_bay == dest_bay
        && cur_row == dest_row
    {
        return Err("Destination stack matches current container stack".to_string());
    }

    let stacks = build_stacks(in_yard);
    let src_stack = stacks
        .get(&(cur_block.clone(), cur_bay, cur_row))
        .map(|v| v.as_slice())
        .unwrap_or(&[]);
    let max_tier_in_stack = src_stack
        .iter()
        .filter_map(|c| c.tier)
        .max()
        .unwrap_or(cur_tier);
    if cur_tier < max_tier_in_stack {
        let blockers = max_tier_in_stack - cur_tier;
        return Err(format!(
            "Cannot manually relocate buried container {} (T{} under {} upper tier(s))",
            target.container_no, cur_tier, blockers
        ));
    }

    let dest_block = blocks
        .iter()
        .find(|b| b.code.eq_ignore_ascii_case(dest_block_code))
        .ok_or_else(|| format!("Unknown destination block '{}'", dest_block_code))?;

    if dest_bay < 1 || dest_bay > dest_block.bays || dest_row < 1 || dest_row > dest_block.rows {
        return Err(format!(
            "Destination {}-{:02}-{:02} is outside block bounds ({} bays x {} rows)",
            dest_block.code, dest_bay, dest_row, dest_block.bays, dest_block.rows
        ));
    }

    let dest_stack = stacks
        .get(&(dest_block.code.clone(), dest_bay, dest_row))
        .map(|v| v.as_slice())
        .unwrap_or(&[]);

    let dest_tier = check_stack_legality(
        dest_block,
        dest_stack,
        target.size_ft,
        &target.cargo_type,
        target.weight_tons,
    )?;

    Ok(YardSlot {
        block_code: dest_block.code.clone(),
        bay: dest_bay,
        row_num: dest_row,
        tier: dest_tier,
    })
}

/// Expected Departure Time (EDT) + Yard Stability Heuristic Slot Optimizer:
/// Scores every legal ground/stack slot to minimize future crane rehandling:
/// - Strongly prefers placing earlier-pickup containers ON TOP of later-pickup containers (0 future shifts!)
/// - Rewards placing heavier containers on Tier 1 and lighter containers higher
/// - Keeps Dry containers out of scarce Reefer/Hazmat specialty blocks unless necessary
pub fn recommend_grounding_slot(
    blocks: &[YardBlock],
    in_yard: &[ContainerRecord],
    size_ft: i32,
    cargo_type: &str,
    weight_tons: f64,
    expected_pickup_days: i32,
) -> Option<SlotRecommendation> {
    let stacks = build_stacks(in_yard);
    let mut best: Option<SlotRecommendation> = None;

    for block in blocks {
        for bay in 1..=block.bays {
            for row in 1..=block.rows {
                let stack = stacks
                    .get(&(block.code.clone(), bay, row))
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);

                let Ok(tier) = check_stack_legality(block, stack, size_ft, cargo_type, weight_tons)
                else {
                    continue;
                };

                let mut score = 100.0;
                let mut reasons: Vec<&str> = Vec::new();

                // Preserve specialty blocks for specialty cargo
                if cargo_type.eq_ignore_ascii_case("DRY") {
                    if block.has_reefer_plugs {
                        score -= 35.0;
                    }
                    if block.allow_hazmat {
                        score -= 30.0;
                    }
                }

                if stack.is_empty() {
                    // Empty ground slot: great for heavy or long-dwell containers
                    score += 12.0;
                    if weight_tons >= 22.0 {
                        score += 10.0;
                        reasons.push("heavy base stability");
                    }
                    if expected_pickup_days >= 5 {
                        score += 8.0;
                        reasons.push("long-dwell ground base");
                    } else {
                        reasons.push("open ground slot");
                    }
                } else {
                    // EDT Rehandling Avoidance: compare pickup day against every container underneath
                    let min_below_pickup = stack
                        .iter()
                        .map(|c| c.expected_pickup_days)
                        .min()
                        .unwrap_or(99);

                    if expected_pickup_days <= min_below_pickup {
                        score += 24.0;
                        reasons.push("zero-rehandling EDT stack");
                    } else {
                        // Blocking an earlier-departing container incurs heavy penalty!
                        let blocking_count = stack
                            .iter()
                            .filter(|c| c.expected_pickup_days < expected_pickup_days)
                            .count();
                        score -= (blocking_count as f64) * 28.0;
                        reasons.push("incurs future rehandling");
                    }

                    // Prefer lighter containers stacked on top of heavier ones
                    if let Some(below) = stack.last() {
                        if weight_tons <= below.weight_tons {
                            score += 6.0;
                        }
                    }
                    // Slight preference for lower tier when equal
                    score -= (tier as f64) * 2.5;
                }

                // Prefer bays closer to gate (lower bay index)
                score -= (bay as f64) * 0.4;

                let slot = YardSlot {
                    block_code: block.code.clone(),
                    bay,
                    row_num: row,
                    tier,
                };
                let rec = SlotRecommendation {
                    slot_code: slot.format_code(),
                    slot,
                    score: (score * 10.0).round() / 10.0,
                    reason: if reasons.is_empty() {
                        "optimal yard slot".to_string()
                    } else {
                        reasons.join(", ")
                    },
                };

                if best.as_ref().map(|b| rec.score > b.score).unwrap_or(true) {
                    best = Some(rec);
                }
            }
        }
    }

    best
}

/// Plans the minimum-distance crane rehandling sequence required to extract a buried container.
/// Moves blocking upper containers top-down into the nearest legal slot in the same bay/block.
pub fn plan_rehandling_moves(
    blocks: &[YardBlock],
    in_yard: &[ContainerRecord],
    target: &ContainerRecord,
) -> Result<Vec<RehandlingMove>, String> {
    let (Some(t_block), Some(t_bay), Some(t_row), Some(t_tier)) =
        (&target.block_code, target.bay, target.row_num, target.tier)
    else {
        return Err("Target container has no active yard coordinates".to_string());
    };

    let mut stacks = build_stacks(in_yard);
    let target_key = (t_block.clone(), t_bay, t_row);

    // Collect blocking containers strictly above target, ordered top-down (highest tier first!)
    let mut blockers: Vec<ContainerRecord> = stacks
        .get(&target_key)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c.tier.unwrap_or(0) > t_tier)
        .collect();
    blockers.sort_by_key(|a| std::cmp::Reverse(a.tier.unwrap_or(0)));

    let mut moves = Vec::new();

    for (idx, blocker) in blockers.into_iter().enumerate() {
        let from_slot = YardSlot {
            block_code: t_block.clone(),
            bay: t_bay,
            row_num: t_row,
            tier: blocker.tier.unwrap_or(1),
        };

        // Remove blocker from virtual source stack
        if let Some(src) = stacks.get_mut(&target_key) {
            src.retain(|c| c.id != blocker.id);
        }

        // Find nearest legal destination stack (excluding the target's own stack!)
        let mut best_dest: Option<(f64, YardSlot)> = None;
        for block in blocks {
            for bay in 1..=block.bays {
                for row in 1..=block.rows {
                    if block.code == *t_block && bay == t_bay && row == t_row {
                        continue;
                    }
                    let dest_key = (block.code.clone(), bay, row);
                    let dest_stack = stacks.get(&dest_key).map(|v| v.as_slice()).unwrap_or(&[]);
                    let Ok(dest_tier) = check_stack_legality(
                        block,
                        dest_stack,
                        blocker.size_ft,
                        &blocker.cargo_type,
                        blocker.weight_tons,
                    ) else {
                        continue;
                    };

                    // Distance heuristic: same block & same bay = minimal RTG trolley travel!
                    let block_penalty = if block.code == *t_block { 0.0 } else { 50.0 };
                    let bay_dist = (bay - t_bay).abs() as f64 * 4.0;
                    let row_dist = (row - t_row).abs() as f64 * 1.0;
                    let edt_penalty = dest_stack
                        .iter()
                        .filter(|c| c.expected_pickup_days < blocker.expected_pickup_days)
                        .count() as f64
                        * 12.0;
                    let cost = block_penalty + bay_dist + row_dist + edt_penalty + (dest_tier as f64);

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
        }

        let Some((_, to_slot)) = best_dest else {
            return Err(format!(
                "Yard capacity full: no legal relocation slot available for blocking container {}",
                blocker.container_no
            ));
        };

        // Place blocker onto virtual destination stack so subsequent moves see accurate height
        let mut moved = blocker.clone();
        moved.block_code = Some(to_slot.block_code.clone());
        moved.bay = Some(to_slot.bay);
        moved.row_num = Some(to_slot.row_num);
        moved.tier = Some(to_slot.tier);
        stacks
            .entry((to_slot.block_code.clone(), to_slot.bay, to_slot.row_num))
            .or_default()
            .push(moved);

        moves.push(RehandlingMove {
            step: idx + 1,
            container_id: blocker.id,
            container_no: blocker.container_no,
            from_code: from_slot.format_code(),
            to_code: to_slot.format_code(),
            from_slot,
            to_slot,
        });
    }

    Ok(moves)
}

#[cfg(test)]
pub(crate) mod test_helpers {
    use super::*;
    use chrono::Utc;
    use uuid::Uuid;

    pub fn mk_block(code: &str, bays: i32, rows: i32, max_tiers: i32, reefer: bool, hazmat: bool) -> YardBlock {
        YardBlock {
            code: code.to_string(),
            name: format!("Block {}", code),
            bays,
            rows,
            max_tiers,
            has_reefer_plugs: reefer,
            allow_hazmat: hazmat,
        }
    }

    pub fn mk_container(
        no: &str,
        size: i32,
        cargo: &str,
        weight: f64,
        pickup: i32,
        slot: (&str, i32, i32, i32),
    ) -> ContainerRecord {
        ContainerRecord {
            id: Uuid::new_v4(),
            container_no: no.to_string(),
            shipping_line: "MAERSK".to_string(),
            size_ft: size,
            cargo_type: cargo.to_string(),
            weight_tons: weight,
            expected_pickup_days: pickup,
            block_code: Some(slot.0.to_string()),
            bay: Some(slot.1),
            row_num: Some(slot.2),
            tier: Some(slot.3),
            status: "IN_YARD".to_string(),
            on_hold: false,
            hold_reason: None,
            reefer_setpoint_c: if cargo == "REEFER" { Some(-18.0) } else { None },
            last_temp_c: if cargo == "REEFER" { Some(-18.0) } else { None },
            temp_alert: false,
            gate_in_at: Utc::now(),
            gate_out_at: None,
            total_billed_usd: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::*;
    use super::*;

    #[test]
    fn enforces_all_four_maritime_stacking_physics_rules() {
        let dry_block = mk_block("A", 3, 3, 4, false, false);
        let reefer_block = mk_block("B", 3, 3, 4, true, false);
        let haz_block = mk_block("C", 3, 3, 2, false, true);
        let hybrid_block = mk_block("H", 2, 2, 4, true, true);

        let base_40 = mk_container("MSKU1000001", 40, "DRY", 20.0, 6, ("A", 1, 1, 1));
        let reefer_base = mk_container("MNBU1000001", 40, "REEFER", 22.0, 4, ("H", 1, 1, 1));

        // 1. Reefer plugs & IMO hazmat certification
        assert!(check_stack_legality(&dry_block, &[], 40, "REEFER", 20.0).is_err());
        assert!(check_stack_legality(&reefer_block, &[], 40, "REEFER", 20.0).is_ok());
        assert!(check_stack_legality(&dry_block, &[], 20, "HAZMAT", 18.0).is_err());
        assert!(check_stack_legality(&haz_block, &[], 20, "HAZMAT", 18.0).is_ok());

        // 2. 20ft vs 40ft corner-casting mismatch
        assert!(check_stack_legality(&dry_block, std::slice::from_ref(&base_40), 20, "DRY", 15.0).is_err());

        // 3. Heavy-on-light >6t stability violation
        assert!(check_stack_legality(&dry_block, std::slice::from_ref(&base_40), 40, "DRY", 26.5).is_err());
        assert!(check_stack_legality(&dry_block, &[base_40], 40, "DRY", 26.0).is_ok());

        // 4. IMO Hazmat + Reefer segregation
        assert!(check_stack_legality(&hybrid_block, &[reefer_base], 40, "HAZMAT", 20.0).is_err());

        // 5. Max tier overflow
        let h1 = mk_container("HLXU1000001", 20, "HAZMAT", 18.0, 4, ("C", 1, 1, 1));
        let h2 = mk_container("HLXU1000002", 20, "HAZMAT", 16.0, 3, ("C", 1, 1, 2));
        assert!(check_stack_legality(&haz_block, &[h1, h2], 20, "HAZMAT", 15.0).is_err());
    }

    #[test]
    fn edt_optimizer_stacks_earlier_pickup_on_top_of_later_pickup() {
        let blocks = vec![mk_block("A", 3, 3, 4, false, false)];
        let late_c = mk_container("MSKU1000001", 40, "DRY", 24.0, 10, ("A", 1, 1, 1));

        let rec = recommend_grounding_slot(&blocks, &[late_c], 40, "DRY", 18.0, 2).unwrap();
        assert_eq!(rec.slot.block_code, "A");
        assert_eq!(rec.slot.bay, 1);
        assert_eq!(rec.slot.row_num, 1);
        assert_eq!(rec.slot.tier, 2);
        assert!(rec.reason.contains("zero-rehandling"));
    }

    #[test]
    fn dry_container_avoids_specialty_reefer_and_hazmat_blocks() {
        let blocks = vec![
            mk_block("B", 2, 2, 4, true, false),
            mk_block("C", 2, 2, 3, false, true),
            mk_block("A", 2, 2, 4, false, false),
        ];
        let rec = recommend_grounding_slot(&blocks, &[], 40, "DRY", 20.0, 4).unwrap();
        assert_eq!(rec.slot.block_code, "A");
    }

    #[test]
    fn rehandling_planner_relocates_two_blocking_containers_top_down() {
        let blocks = vec![mk_block("A", 3, 3, 4, false, false)];
        let bottom = mk_container("MSKU1000001", 40, "DRY", 24.0, 1, ("A", 1, 1, 1));
        let mid = mk_container("MSCU2000002", 40, "DRY", 20.0, 5, ("A", 1, 1, 2));
        let top = mk_container("CMAU3000003", 40, "DRY", 16.0, 7, ("A", 1, 1, 3));

        let moves = plan_rehandling_moves(&blocks, &[bottom.clone(), mid, top], &bottom)
            .expect("should plan 2 moves");
        assert_eq!(moves.len(), 2);
        assert_eq!(moves[0].container_no, "CMAU3000003");
        assert_eq!(moves[1].container_no, "MSCU2000002");
        assert_eq!(moves[0].to_slot.bay, 1);
        assert_eq!(moves[1].to_slot.bay, 1);
    }

    #[test]
    fn manual_relocate_rejects_buried_and_accepts_top_of_stack() {
        let blocks = vec![mk_block("A", 3, 3, 4, false, false)];
        let bottom = mk_container("MSKU1000001", 40, "DRY", 24.0, 1, ("A", 1, 1, 1));
        let top = mk_container("CMAU3000003", 40, "DRY", 16.0, 5, ("A", 1, 1, 2));
        let yard = vec![bottom.clone(), top.clone()];

        // Buried bottom container cannot relocate directly
        let buried_err = validate_manual_relocate(&blocks, &yard, &bottom, "A", 1, 2).unwrap_err();
        assert!(buried_err.contains("buried"));

        // Moving to same stack is rejected
        assert!(validate_manual_relocate(&blocks, &yard, &top, "A", 1, 1).is_err());

        // Top container relocating to open A-01-02 succeeds at Tier 1
        let dest = validate_manual_relocate(&blocks, &yard, &top, "A", 1, 2).expect("legal move");
        assert_eq!(dest.block_code, "A");
        assert_eq!(dest.bay, 1);
        assert_eq!(dest.row_num, 2);
        assert_eq!(dest.tier, 1);
    }

    #[test]
    fn returns_none_and_error_when_yard_has_zero_legal_capacity() {
        let tiny_block = vec![mk_block("A", 1, 1, 2, false, false)];
        let c1 = mk_container("MSKU1000001", 40, "DRY", 24.0, 1, ("A", 1, 1, 1));
        let c2 = mk_container("MSCU2000002", 40, "DRY", 20.0, 4, ("A", 1, 1, 2));
        let full_yard = vec![c1.clone(), c2];

        assert!(recommend_grounding_slot(&tiny_block, &full_yard, 40, "DRY", 18.0, 2).is_none());
        let err = plan_rehandling_moves(&tiny_block, &full_yard, &c1).unwrap_err();
        assert!(err.contains("capacity full"));
    }
}

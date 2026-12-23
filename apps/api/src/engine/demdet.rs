use crate::models::{DemDetInvoice, DemDetLine};

/// Tiered Maritime DEM/DET (Demurrage & Detention) Billing Engine:
/// - Dry containers: 5 free days | Reefer containers: 3 free days | Hazmat: 3 free days
/// - Progressive daily rates after free time (days 1-5, days 6-10, days 11+)
/// - Reefer live power & temperature monitoring surcharge ($45/day from Day 1)
/// - RTG Crane lift fee ($30 for 20ft / $40 for 40ft) + extra rehandling shift fee ($25 per buried move)
pub fn calculate_demdet(
    size_ft: i32,
    cargo_type: &str,
    dwell_days: i32,
    rehandling_moves: usize,
) -> DemDetInvoice {
    let safe_dwell = dwell_days.max(1);
    let is_40ft = size_ft >= 40;
    let is_reefer = cargo_type.eq_ignore_ascii_case("REEFER");
    let is_hazmat = cargo_type.eq_ignore_ascii_case("HAZMAT");

    let free_days = if is_reefer || is_hazmat { 3 } else { 5 };
    let chargeable_days = (safe_dwell - free_days).max(0);

    let (t1_rate, t2_rate, t3_rate): (f64, f64, f64) = if is_40ft {
        (55.0, 85.0, 130.0)
    } else {
        (35.0, 55.0, 85.0)
    };
    let hazmat_mult: f64 = if is_hazmat { 1.35 } else { 1.0 };

    let mut lines: Vec<DemDetLine> = Vec::new();
    let mut demurrage = 0.0;

    let d1 = chargeable_days.min(5);
    if d1 > 0 {
        let r = (t1_rate * hazmat_mult).round();
        let sub = (d1 as f64) * r;
        demurrage += sub;
        lines.push(DemDetLine {
            label: format!("Demurrage Tier 1 (Days 1-5 post-free, {}ft)", size_ft),
            days: d1,
            rate_usd: r,
            subtotal_usd: sub,
        });
    }

    let d2 = (chargeable_days - 5).clamp(0, 5);
    if d2 > 0 {
        let r = (t2_rate * hazmat_mult).round();
        let sub = (d2 as f64) * r;
        demurrage += sub;
        lines.push(DemDetLine {
            label: format!("Demurrage Tier 2 (Days 6-10 post-free, {}ft)", size_ft),
            days: d2,
            rate_usd: r,
            subtotal_usd: sub,
        });
    }

    let d3 = (chargeable_days - 10).max(0);
    if d3 > 0 {
        let r = (t3_rate * hazmat_mult).round();
        let sub = (d3 as f64) * r;
        demurrage += sub;
        lines.push(DemDetLine {
            label: format!("Demurrage Tier 3 (Days 11+ overdue, {}ft)", size_ft),
            days: d3,
            rate_usd: r,
            subtotal_usd: sub,
        });
    }

    let reefer_power = if is_reefer {
        let rate = 45.0;
        let sub = (safe_dwell as f64) * rate;
        lines.push(DemDetLine {
            label: "Reefer Plug-In Electricity & Temp Monitoring".to_string(),
            days: safe_dwell,
            rate_usd: rate,
            subtotal_usd: sub,
        });
        sub
    } else {
        0.0
    };

    let gate_lift = if is_40ft { 40.0 } else { 30.0 };
    lines.push(DemDetLine {
        label: format!("RTG Gate-Out Lift-On ({}ft)", size_ft),
        days: 1,
        rate_usd: gate_lift,
        subtotal_usd: gate_lift,
    });

    let rehandling_fee = (rehandling_moves as f64) * 25.0;
    if rehandling_moves > 0 {
        lines.push(DemDetLine {
            label: format!(
                "Crane Rehandling / Shifting ({} blocking moves)",
                rehandling_moves
            ),
            days: rehandling_moves as i32,
            rate_usd: 25.0,
            subtotal_usd: rehandling_fee,
        });
    }

    let total = demurrage + reefer_power + gate_lift + rehandling_fee;

    DemDetInvoice {
        dwell_days: safe_dwell,
        free_days,
        chargeable_days,
        demurrage_usd: demurrage,
        reefer_power_usd: reefer_power,
        rehandling_moves,
        rehandling_fee_usd: rehandling_fee,
        gate_lift_fee_usd: gate_lift,
        total_usd: total,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_container_within_free_days_only_pays_gate_lift() {
        let inv = calculate_demdet(40, "DRY", 4, 0);
        assert_eq!(inv.free_days, 5);
        assert_eq!(inv.chargeable_days, 0);
        assert_eq!(inv.demurrage_usd, 0.0);
        assert_eq!(inv.total_usd, 40.0);
    }

    #[test]
    fn overdue_reefer_with_rehandling_computes_all_tiers_and_power() {
        // 15 days dwell, REEFER 40ft (3 free -> 12 chargeable: 5*55 + 5*85 + 2*130 = 960)
        // Power: 15 * 45 = 675 | Lift: 40 | 2 rehandling shifts: 50 | Total = 1725
        let inv = calculate_demdet(40, "REEFER", 15, 2);
        assert_eq!(inv.chargeable_days, 12);
        assert_eq!(inv.demurrage_usd, 960.0);
        assert_eq!(inv.reefer_power_usd, 675.0);
        assert_eq!(inv.rehandling_fee_usd, 50.0);
        assert_eq!(inv.total_usd, 1725.0);
    }

    #[test]
    fn hazmat_20ft_applies_135_pct_surcharge_and_30_usd_lift() {
        // 6 days dwell, HAZMAT 20ft (3 free -> 3 chargeable: 3 * round(35*1.35=47.25 -> 47) = 141)
        // Lift: 30 | Total = 171
        let inv = calculate_demdet(20, "HAZMAT", 6, 0);
        assert_eq!(inv.free_days, 3);
        assert_eq!(inv.chargeable_days, 3);
        assert_eq!(inv.demurrage_usd, 141.0);
        assert_eq!(inv.gate_lift_fee_usd, 30.0);
        assert_eq!(inv.total_usd, 171.0);
    }

    #[test]
    fn clamps_zero_or_negative_dwell_days_to_one() {
        let inv = calculate_demdet(20, "REEFER", 0, 0);
        assert_eq!(inv.dwell_days, 1);
        assert_eq!(inv.reefer_power_usd, 45.0);
        assert_eq!(inv.total_usd, 75.0);
    }

    #[test]
    fn dry_20ft_long_dwell_crosses_all_three_progressive_tiers() {
        // 18 days dwell, DRY 20ft (5 free -> 13 chargeable: 5*35 + 5*55 + 3*85 = 175 + 275 + 255 = 705)
        // Lift: 30 | Total = 735
        let inv = calculate_demdet(20, "DRY", 18, 0);
        assert_eq!(inv.chargeable_days, 13);
        assert_eq!(inv.demurrage_usd, 705.0);
        assert_eq!(inv.total_usd, 735.0);
        assert_eq!(inv.lines.len(), 4); // 3 demurrage tiers + 1 lift
    }
}

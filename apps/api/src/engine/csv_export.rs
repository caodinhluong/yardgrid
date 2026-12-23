use crate::models::{ContainerRecord, YardMovement, YardSlot};

/// RFC 4180 CSV field escaping with spreadsheet formula-injection neutralization.
/// Keeps genuine signed numbers (e.g. "-18.0") intact while neutralizing formulas (`=`, `+`, `@`, `-CMD`).
pub fn csv_escape(raw: &str) -> String {
    let mut s = raw.to_string();
    let is_formula_risk = match s.chars().next() {
        Some('=' | '+' | '@' | '\t' | '\r') => true,
        Some('-') => s.parse::<f64>().is_err(),
        _ => false,
    };
    if is_formula_risk {
        s.insert(0, '\'');
    }
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub fn export_manifest_csv(containers: &[ContainerRecord]) -> String {
    let mut out = String::from(
        "container_no,shipping_line,size_ft,cargo_type,weight_tons,expected_pickup_days,slot_code,on_hold,hold_reason,reefer_setpoint_c,last_temp_c,temp_alert,gate_in_at\n",
    );
    for c in containers {
        let slot_code = match (&c.block_code, c.bay, c.row_num, c.tier) {
            (Some(b), Some(bay), Some(r), Some(t)) => YardSlot {
                block_code: b.clone(),
                bay,
                row_num: r,
                tier: t,
            }
            .format_code(),
            _ => String::new(),
        };
        let row = [
            csv_escape(&c.container_no),
            csv_escape(&c.shipping_line),
            c.size_ft.to_string(),
            csv_escape(&c.cargo_type),
            format!("{:.1}", c.weight_tons),
            c.expected_pickup_days.to_string(),
            csv_escape(&slot_code),
            c.on_hold.to_string(),
            csv_escape(c.hold_reason.as_deref().unwrap_or("")),
            c.reefer_setpoint_c
                .map(|v| format!("{:.1}", v))
                .unwrap_or_default(),
            c.last_temp_c
                .map(|v| format!("{:.1}", v))
                .unwrap_or_default(),
            c.temp_alert.to_string(),
            csv_escape(&c.gate_in_at.to_rfc3339()),
        ]
        .join(",");
        out.push_str(&row);
        out.push('\n');
    }
    out
}

pub fn export_movements_csv(movements: &[YardMovement]) -> String {
    let mut out = String::from(
        "timestamp,move_type,container_no,from_slot,to_slot,actor_email,notes\n",
    );
    for m in movements {
        let row = [
            csv_escape(&m.created_at.to_rfc3339()),
            csv_escape(&m.move_type),
            csv_escape(&m.container_no),
            csv_escape(m.from_slot.as_deref().unwrap_or("")),
            csv_escape(m.to_slot.as_deref().unwrap_or("")),
            csv_escape(m.actor_email.as_deref().unwrap_or("system")),
            csv_escape(&m.notes),
        ]
        .join(",");
        out.push_str(&row);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::optimizer::test_helpers::mk_container;

    #[test]
    fn escapes_commas_quotes_and_neutralizes_spreadsheet_formulas() {
        assert_eq!(csv_escape("MAERSK"), "MAERSK");
        assert_eq!(csv_escape("Hello, \"Port\""), "\"Hello, \"\"Port\"\"\"");
        assert_eq!(csv_escape("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
        assert_eq!(csv_escape("+SUM(A1:A2)"), "'+SUM(A1:A2)");
        assert_eq!(csv_escape("-18.5"), "-18.5");
        assert_eq!(csv_escape("-HYPERLINK(x)"), "'-HYPERLINK(x)");
    }

    #[test]
    fn exports_manifest_with_headers_and_slot_code() {
        let mut c = mk_container("MSKU9070323", 40, "REEFER", 25.0, 2, ("B", 1, 2, 1));
        c.on_hold = true;
        c.hold_reason = Some("Customs Hold, Lane 2".to_string());
        let csv = export_manifest_csv(&[c]);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("container_no,shipping_line"));
        assert!(lines[1].contains("MSKU9070323"));
        assert!(lines[1].contains("B-01-02-T1"));
        assert!(lines[1].contains("\"Customs Hold, Lane 2\""));
        assert!(lines[1].contains("-18.0"));
    }

    #[test]
    fn exports_movements_csv_with_actor_fallback_and_formula_guard() {
        use chrono::Utc;
        use uuid::Uuid;

        let mv = YardMovement {
            id: Uuid::new_v4(),
            container_id: Uuid::new_v4(),
            container_no: "MSKU9070323".to_string(),
            move_type: "SHIFT".to_string(),
            from_slot: Some("A-01-01-T4".to_string()),
            to_slot: Some("A-01-04-T1".to_string()),
            notes: "=SUM(1,2) shift".to_string(),
            actor_email: None,
            created_at: Utc::now(),
        };
        let csv = export_movements_csv(&[mv]);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("timestamp,move_type,container_no"));
        assert!(lines[1].contains("SHIFT,MSKU9070323,A-01-01-T4,A-01-04-T1,system,\"'=SUM(1,2) shift\""));
    }
}

use chrono::{Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    auth::hash_password,
    engine::{iso6346::make_valid_container_no, reefer::evaluate_reefer_reading},
};

pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::Error> {
    let statements = [
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id UUID PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            full_name TEXT NOT NULL,
            role TEXT NOT NULL,
            password_hash TEXT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS yard_blocks (
            code TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            bays INTEGER NOT NULL,
            rows INTEGER NOT NULL,
            max_tiers INTEGER NOT NULL DEFAULT 4,
            has_reefer_plugs BOOLEAN NOT NULL DEFAULT FALSE,
            allow_hazmat BOOLEAN NOT NULL DEFAULT FALSE
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS containers (
            id UUID PRIMARY KEY,
            container_no TEXT NOT NULL,
            shipping_line TEXT NOT NULL,
            size_ft INTEGER NOT NULL,
            cargo_type TEXT NOT NULL,
            weight_tons DOUBLE PRECISION NOT NULL,
            expected_pickup_days INTEGER NOT NULL DEFAULT 5,
            block_code TEXT REFERENCES yard_blocks(code),
            bay INTEGER,
            row_num INTEGER,
            tier INTEGER,
            status TEXT NOT NULL DEFAULT 'IN_YARD',
            on_hold BOOLEAN NOT NULL DEFAULT FALSE,
            hold_reason TEXT,
            reefer_setpoint_c DOUBLE PRECISION,
            last_temp_c DOUBLE PRECISION,
            temp_alert BOOLEAN NOT NULL DEFAULT FALSE,
            gate_in_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            gate_out_at TIMESTAMPTZ,
            total_billed_usd DOUBLE PRECISION NOT NULL DEFAULT 0
        )
        "#,
        // Idempotent v1 -> v2 column upgrades
        "ALTER TABLE containers ADD COLUMN IF NOT EXISTS on_hold BOOLEAN NOT NULL DEFAULT FALSE",
        "ALTER TABLE containers ADD COLUMN IF NOT EXISTS hold_reason TEXT",
        "ALTER TABLE containers ADD COLUMN IF NOT EXISTS reefer_setpoint_c DOUBLE PRECISION",
        "ALTER TABLE containers ADD COLUMN IF NOT EXISTS last_temp_c DOUBLE PRECISION",
        "ALTER TABLE containers ADD COLUMN IF NOT EXISTS temp_alert BOOLEAN NOT NULL DEFAULT FALSE",
        r#"
        CREATE UNIQUE INDEX IF NOT EXISTS uq_active_yard_slot
        ON containers (block_code, bay, row_num, tier)
        WHERE status = 'IN_YARD'
        "#,
        r#"
        CREATE UNIQUE INDEX IF NOT EXISTS uq_active_container_no
        ON containers (container_no)
        WHERE status = 'IN_YARD'
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS yard_movements (
            id UUID PRIMARY KEY,
            container_id UUID NOT NULL REFERENCES containers(id) ON DELETE CASCADE,
            container_no TEXT NOT NULL,
            move_type TEXT NOT NULL,
            from_slot TEXT,
            to_slot TEXT,
            notes TEXT NOT NULL DEFAULT '',
            actor_email TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
        "ALTER TABLE yard_movements ADD COLUMN IF NOT EXISTS actor_email TEXT",
        r#"
        CREATE INDEX IF NOT EXISTS idx_movements_created
        ON yard_movements (created_at DESC)
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS reefer_readings (
            id UUID PRIMARY KEY,
            container_id UUID NOT NULL REFERENCES containers(id) ON DELETE CASCADE,
            container_no TEXT NOT NULL,
            temp_c DOUBLE PRECISION NOT NULL,
            setpoint_c DOUBLE PRECISION NOT NULL,
            power_ok BOOLEAN NOT NULL DEFAULT TRUE,
            is_excursion BOOLEAN NOT NULL DEFAULT FALSE,
            severity TEXT NOT NULL DEFAULT 'OK',
            recorded_by TEXT NOT NULL,
            recorded_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_reefer_readings_time
        ON reefer_readings (recorded_at DESC)
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS audit_logs (
            id UUID PRIMARY KEY,
            actor_email TEXT NOT NULL,
            actor_role TEXT NOT NULL,
            action TEXT NOT NULL,
            entity_id TEXT,
            summary TEXT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_audit_logs_created
        ON audit_logs (created_at DESC)
        "#,
    ];

    for sql in statements {
        sqlx::query(sql).execute(pool).await?;
    }
    Ok(())
}

pub async fn seed_demo_users(pool: &PgPool) -> Result<(), sqlx::Error> {
    let demo_users = [
        (
            "planner@haiphong-icd.vn",
            "Nguyen Minh Tuan (Yard Planner)",
            "YARD_PLANNER",
            "Planner@2026",
        ),
        (
            "crane@haiphong-icd.vn",
            "Tran Quoc Bao (RTG Crane Operator)",
            "CRANE_OPERATOR",
            "Crane@2026",
        ),
        (
            "customs@haiphong-icd.vn",
            "Le Thu Ha (Customs Viewer)",
            "VIEWER",
            "Viewer@2026",
        ),
    ];

    for (email, full_name, role, password) in demo_users {
        let exists: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE email = $1")
            .bind(email)
            .fetch_one(pool)
            .await?;
        if exists.0 == 0 {
            let pw_hash = hash_password(password);
            sqlx::query(
                "INSERT INTO users (id, email, full_name, role, password_hash)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(Uuid::new_v4())
            .bind(email)
            .bind(full_name)
            .bind(role)
            .bind(pw_hash)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

pub async fn seed_demo_terminal(pool: &PgPool) -> Result<(), sqlx::Error> {
    seed_demo_users(pool).await?;

    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM yard_blocks")
        .fetch_one(pool)
        .await?;
    if count.0 > 0 {
        return Ok(());
    }

    // 3 Terminal Blocks at Hai Phong ICD
    let blocks = [
        ("A", "Block A · Dry Import/Export", 6, 4, 4, false, false),
        ("B", "Block B · Reefer Plug Zone (-18°C)", 4, 4, 4, true, false),
        ("C", "Block C · IMO Hazmat & Special", 4, 4, 3, false, true),
    ];
    for (code, name, bays, rows, max_tiers, reefer, hazmat) in blocks {
        sqlx::query(
            "INSERT INTO yard_blocks (code, name, bays, rows, max_tiers, has_reefer_plugs, allow_hazmat)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(code)
        .bind(name)
        .bind(bays)
        .bind(rows)
        .bind(max_tiers)
        .bind(reefer)
        .bind(hazmat)
        .execute(pool)
        .await?;
    }

    // Seed realistic stacked ISO 6346 containers across Blocks A, B, C
    // (prefix, serial, line, size_ft, cargo, weight_t, dwell_days_ago, pickup_days, block, bay, row, tier, on_hold, hold_reason, setpoint, actual_temp)
    #[allow(clippy::type_complexity)]
    let seeds: Vec<(
        &str,
        u32,
        &str,
        i32,
        &str,
        f64,
        i64,
        i32,
        &str,
        i32,
        i32,
        i32,
        bool,
        Option<&str>,
        Option<f64>,
        Option<f64>,
    )> = vec![
        // Block A Bay 1 Row 1: 4-tier deep stack (Tier 1 is 12d overdue & pickup=1 -> 3 rehandles + EDT inversions!)
        ("MSKU", 907032, "MAERSK", 40, "DRY", 26.4, 12, 1, "A", 1, 1, 1, false, None, None, None),
        ("MSCU", 482190, "MSC", 40, "DRY", 23.1, 7, 3, "A", 1, 1, 2, false, None, None, None),
        ("CMAU", 310442, "CMA CGM", 40, "DRY", 21.0, 4, 5, "A", 1, 1, 3, false, None, None, None),
        ("COSU", 772910, "COSCO", 40, "DRY", 18.2, 2, 2, "A", 1, 1, 4, false, None, None, None),
        // Block A Bay 1 Row 2: 2-tier 40ft stack (properly ordered EDT: T1=4d, T2=2d)
        ("ONEU", 614820, "ONE", 40, "DRY", 24.5, 6, 4, "A", 1, 2, 1, false, None, None, None),
        ("EISU", 229104, "EVERGREEN", 40, "DRY", 19.8, 3, 2, "A", 1, 2, 2, false, None, None, None),
        // Block A Bay 1 Row 3: 20ft inverted stack (T1=2d under T2=5d)
        ("MSKU", 118402, "MAERSK", 20, "DRY", 17.5, 8, 2, "A", 1, 3, 1, false, None, None, None),
        ("HLXU", 550912, "HAPAG-LLOYD", 20, "DRY", 14.2, 2, 5, "A", 1, 3, 2, false, None, None, None),
        // Block A Bay 2 Row 1: 3-tier inverted stack (T1=1d, T2=4d, T3=6d)
        ("CMAU", 881203, "CMA CGM", 40, "DRY", 25.0, 9, 1, "A", 2, 1, 1, false, None, None, None),
        ("MSCU", 994120, "MSC", 40, "DRY", 22.4, 5, 4, "A", 2, 1, 2, false, None, None, None),
        ("COSU", 104882, "COSCO", 40, "DRY", 17.9, 1, 6, "A", 2, 1, 3, false, None, None, None),
        // Block A Bay 2 Row 2
        ("ONEU", 332901, "ONE", 40, "DRY", 23.8, 3, 7, "A", 2, 2, 1, false, None, None, None),
        ("MSKU", 741290, "MAERSK", 40, "DRY", 20.1, 1, 3, "A", 2, 2, 2, false, None, None, None),
        // Block A Bay 3 & 4
        ("EISU", 448120, "EVERGREEN", 20, "DRY", 16.0, 4, 5, "A", 3, 1, 1, false, None, None, None),
        ("MSCU", 712039, "MSC", 20, "DRY", 15.1, 2, 3, "A", 3, 1, 2, false, None, None, None),
        ("HLXU", 890311, "HAPAG-LLOYD", 40, "DRY", 24.0, 10, 1, "A", 3, 2, 1, false, None, None, None),
        ("CMAU", 219044, "CMA CGM", 40, "DRY", 19.2, 4, 6, "A", 4, 1, 1, false, None, None, None),
        ("COSU", 603912, "COSCO", 40, "DRY", 22.8, 2, 8, "A", 5, 2, 1, false, None, None, None),
        // Block B: Reefer Plug Zone (-18°C Seafood / +2°C Pharma)
        ("MNBU", 309182, "MAERSK", 40, "REEFER", 27.2, 11, 1, "B", 1, 1, 1, false, None, Some(-18.0), Some(-17.8)),
        ("MSCU", 510924, "MSC", 40, "REEFER", 24.0, 5, 3, "B", 1, 1, 2, false, None, Some(-18.0), Some(-15.2)),
        ("CMAU", 740118, "CMA CGM", 40, "REEFER", 21.5, 2, 2, "B", 1, 1, 3, false, None, Some(-18.0), Some(-18.1)),
        ("ONEU", 882014, "ONE", 40, "REEFER", 25.1, 4, 2, "B", 1, 2, 1, false, None, Some(2.0), Some(2.2)),
        ("EISU", 619042, "EVERGREEN", 20, "REEFER", 18.4, 6, 1, "B", 2, 1, 1, false, None, Some(-18.0), Some(-17.9)),
        ("MNBU", 449103, "MAERSK", 20, "REEFER", 16.2, 1, 4, "B", 2, 1, 2, false, None, Some(-20.0), Some(-19.8)),
        // Block C: IMO Hazmat Zone (C-01-01-T1 starts under active Customs Hold)
        (
            "HLXU",
            901283,
            "HAPAG-LLOYD",
            20,
            "HAZMAT",
            19.5,
            7,
            1,
            "C",
            1,
            1,
            1,
            true,
            Some("IMO Class 3 Manifest Inspection — Hai Phong Customs"),
            None,
            None,
        ),
        ("CMAU", 412980, "CMA CGM", 20, "HAZMAT", 17.0, 3, 3, "C", 1, 1, 2, false, None, None, None),
        ("COSU", 519082, "COSCO", 40, "HAZMAT", 23.4, 5, 2, "C", 2, 1, 1, false, None, None, None),
        ("MSCU", 661209, "MSC", 40, "HAZMAT", 20.5, 1, 5, "C", 2, 2, 1, false, None, None, None),
    ];

    for (
        prefix,
        serial,
        line,
        size,
        cargo,
        weight,
        dwell_days,
        pickup,
        block,
        bay,
        row,
        tier,
        on_hold,
        hold_reason,
        setpoint,
        actual_temp,
    ) in seeds
    {
        let id = Uuid::new_v4();
        let no = make_valid_container_no(prefix, serial);
        let gate_in = Utc::now() - Duration::days(dwell_days);

        let eval = match (setpoint, actual_temp) {
            (Some(sp), Some(act)) => Some(evaluate_reefer_reading(sp, act, true)),
            _ => None,
        };
        let temp_alert = eval.as_ref().map(|e| e.is_excursion).unwrap_or(false);

        sqlx::query(
            "INSERT INTO containers
                (id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                 block_code, bay, row_num, tier, status, on_hold, hold_reason, reefer_setpoint_c, last_temp_c, temp_alert, gate_in_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'IN_YARD', $12, $13, $14, $15, $16, $17)",
        )
        .bind(id)
        .bind(&no)
        .bind(line)
        .bind(size)
        .bind(cargo)
        .bind(weight)
        .bind(pickup)
        .bind(block)
        .bind(bay)
        .bind(row)
        .bind(tier)
        .bind(on_hold)
        .bind(hold_reason)
        .bind(setpoint)
        .bind(actual_temp)
        .bind(temp_alert)
        .bind(gate_in)
        .execute(pool)
        .await?;

        let slot_code = format!("{}-{:02}-{:02}-T{}", block, bay, row, tier);
        sqlx::query(
            "INSERT INTO yard_movements (id, container_id, container_no, move_type, to_slot, notes, actor_email, created_at)
             VALUES ($1, $2, $3, 'GATE_IN', $4, $5, $6, $7)",
        )
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(&no)
        .bind(&slot_code)
        .bind(format!(
            "Grounded {}ft {} ({:.1}t) from {}",
            size, cargo, weight, line
        ))
        .bind("crane@haiphong-icd.vn")
        .bind(gate_in)
        .execute(pool)
        .await?;

        if let (Some(sp), Some(act), Some(ev)) = (setpoint, actual_temp, eval) {
            sqlx::query(
                "INSERT INTO reefer_readings
                    (id, container_id, container_no, temp_c, setpoint_c, power_ok, is_excursion, severity, recorded_by, recorded_at)
                 VALUES ($1, $2, $3, $4, $5, TRUE, $6, $7, $8, $9)",
            )
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(&no)
            .bind(act)
            .bind(sp)
            .bind(ev.is_excursion)
            .bind(&ev.severity)
            .bind("crane@haiphong-icd.vn")
            .bind(Utc::now() - Duration::minutes(45))
            .execute(pool)
            .await?;
        }
    }

    sqlx::query(
        "INSERT INTO audit_logs (id, actor_email, actor_role, action, entity_id, summary)
         VALUES ($1, 'planner@haiphong-icd.vn', 'YARD_PLANNER', 'TERMINAL_SEED', 'HAIPHONG-ICD',
                 'Initialized Hai Phong ICD Blocks A/B/C with 28 ISO 6346 containers')",
    )
    .bind(Uuid::new_v4())
    .execute(pool)
    .await?;

    Ok(())
}

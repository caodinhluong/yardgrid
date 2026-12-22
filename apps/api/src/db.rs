use chrono::{Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::engine::iso6346::make_valid_container_no;

pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::Error> {
    let statements = [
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
            gate_in_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            gate_out_at TIMESTAMPTZ,
            total_billed_usd DOUBLE PRECISION NOT NULL DEFAULT 0
        )
        "#,
        r#"
        CREATE UNIQUE INDEX IF NOT EXISTS uq_active_yard_slot
        ON containers (block_code, bay, row_num, tier)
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
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
        r#"
        CREATE INDEX IF NOT EXISTS idx_movements_created
        ON yard_movements (created_at DESC)
        "#,
    ];

    for sql in statements {
        sqlx::query(sql).execute(pool).await?;
    }
    Ok(())
}

pub async fn seed_demo_terminal(pool: &PgPool) -> Result<(), sqlx::Error> {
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
    // (prefix, serial, line, size_ft, cargo, weight_t, dwell_days_ago, pickup_days, block, bay, row, tier)
    let seeds: Vec<(&str, u32, &str, i32, &str, f64, i64, i32, &str, i32, i32, i32)> = vec![
        // Block A Bay 1 Row 1: 4-tier deep stack (Tier 1 is 12 days overdue -> 3 rehandling moves!)
        ("MSKU", 907032, "MAERSK", 40, "DRY", 26.4, 12, 1, "A", 1, 1, 1),
        ("MSCU", 482190, "MSC", 40, "DRY", 23.1, 7, 3, "A", 1, 1, 2),
        ("CMAU", 310442, "CMA CGM", 40, "DRY", 21.0, 4, 5, "A", 1, 1, 3),
        ("COSU", 772910, "COSCO", 40, "DRY", 18.2, 2, 2, "A", 1, 1, 4),
        // Block A Bay 1 Row 2: 2-tier 40ft stack
        ("ONEU", 614820, "ONE", 40, "DRY", 24.5, 6, 4, "A", 1, 2, 1),
        ("EISU", 229104, "EVERGREEN", 40, "DRY", 19.8, 3, 2, "A", 1, 2, 2),
        // Block A Bay 1 Row 3: 20ft stack
        ("MSKU", 118402, "MAERSK", 20, "DRY", 17.5, 8, 2, "A", 1, 3, 1),
        ("HLXU", 550912, "HAPAG-LLOYD", 20, "DRY", 14.2, 2, 5, "A", 1, 3, 2),
        // Block A Bay 2 Row 1: 3-tier stack
        ("CMAU", 881203, "CMA CGM", 40, "DRY", 25.0, 9, 1, "A", 2, 1, 1),
        ("MSCU", 994120, "MSC", 40, "DRY", 22.4, 5, 4, "A", 2, 1, 2),
        ("COSU", 104882, "COSCO", 40, "DRY", 17.9, 1, 6, "A", 2, 1, 3),
        // Block A Bay 2 Row 2
        ("ONEU", 332901, "ONE", 40, "DRY", 23.8, 3, 7, "A", 2, 2, 1),
        ("MSKU", 741290, "MAERSK", 40, "DRY", 20.1, 1, 3, "A", 2, 2, 2),
        // Block A Bay 3 & 4
        ("EISU", 448120, "EVERGREEN", 20, "DRY", 16.0, 4, 5, "A", 3, 1, 1),
        ("MSCU", 712039, "MSC", 20, "DRY", 15.1, 2, 3, "A", 3, 1, 2),
        ("HLXU", 890311, "HAPAG-LLOYD", 40, "DRY", 24.0, 10, 1, "A", 3, 2, 1),
        ("CMAU", 219044, "CMA CGM", 40, "DRY", 19.2, 4, 6, "A", 4, 1, 1),
        ("COSU", 603912, "COSCO", 40, "DRY", 22.8, 2, 8, "A", 5, 2, 1),
        // Block B: Reefer Plug Zone (-18°C Seafood / Pharma)
        ("MNBU", 309182, "MAERSK", 40, "REEFER", 27.2, 11, 1, "B", 1, 1, 1),
        ("MSCU", 510924, "MSC", 40, "REEFER", 24.0, 5, 3, "B", 1, 1, 2),
        ("CMAU", 740118, "CMA CGM", 40, "REEFER", 21.5, 2, 2, "B", 1, 1, 3),
        ("ONEU", 882014, "ONE", 40, "REEFER", 25.1, 4, 2, "B", 1, 2, 1),
        ("EISU", 619042, "EVERGREEN", 20, "REEFER", 18.4, 6, 1, "B", 2, 1, 1),
        ("MNBU", 449103, "MAERSK", 20, "REEFER", 16.2, 1, 4, "B", 2, 1, 2),
        // Block C: IMO Hazmat Zone
        ("HLXU", 901283, "HAPAG-LLOYD", 20, "HAZMAT", 19.5, 7, 1, "C", 1, 1, 1),
        ("CMAU", 412980, "CMA CGM", 20, "HAZMAT", 17.0, 3, 3, "C", 1, 1, 2),
        ("COSU", 519082, "COSCO", 40, "HAZMAT", 23.4, 5, 2, "C", 2, 1, 1),
        ("MSCU", 661209, "MSC", 40, "HAZMAT", 20.5, 1, 5, "C", 2, 2, 1),
    ];

    for (prefix, serial, line, size, cargo, weight, dwell_days, pickup, block, bay, row, tier) in seeds {
        let id = Uuid::new_v4();
        let no = make_valid_container_no(prefix, serial);
        let gate_in = Utc::now() - Duration::days(dwell_days);

        sqlx::query(
            "INSERT INTO containers
                (id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days, block_code, bay, row_num, tier, status, gate_in_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'IN_YARD', $12)",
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
        .bind(gate_in)
        .execute(pool)
        .await?;

        let slot_code = format!("{}-{:02}-{:02}-T{}", block, bay, row, tier);
        sqlx::query(
            "INSERT INTO yard_movements (id, container_id, container_no, move_type, to_slot, notes, created_at)
             VALUES ($1, $2, $3, 'GATE_IN', $4, $5, $6)",
        )
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(&no)
        .bind(&slot_code)
        .bind(format!("Grounded {}ft {} ({:.1}t) from {}", size, cargo, weight, line))
        .bind(gate_in)
        .execute(pool)
        .await?;
    }

    Ok(())
}

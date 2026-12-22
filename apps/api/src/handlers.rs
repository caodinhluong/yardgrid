use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    engine::{
        demdet::calculate_demdet,
        iso6346::{make_valid_container_no, validate_container_no},
        optimizer::{check_stack_legality, plan_rehandling_moves, recommend_grounding_slot},
    },
    models::{ContainerRecord, GateOutPlan, YardBlock, YardMovement, YardSlot},
};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
}

pub async fn health(State(state): State<AppState>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let cnt: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM containers WHERE status = 'IN_YARD'")
        .fetch_one(&state.pool)
        .await
        .map_err(|e| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "degraded", "error": e.to_string() })),
            )
        })?;

    Ok(Json(json!({
        "status": "ok",
        "service": "yardgrid-api",
        "runtime": "rust-axum",
        "containersInYard": cnt.0,
        "timestamp": Utc::now().to_rfc3339()
    })))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YardSnapshot {
    pub blocks: Vec<YardBlock>,
    pub containers: Vec<ContainerRecord>,
    pub movements: Vec<YardMovement>,
    pub kpi: Value,
}

pub async fn get_yard_snapshot(
    State(state): State<AppState>,
) -> Result<Json<YardSnapshot>, (StatusCode, Json<Value>)> {
    let blocks = sqlx::query_as::<_, YardBlock>(
        "SELECT code, name, bays, rows, max_tiers, has_reefer_plugs, allow_hazmat FROM yard_blocks ORDER BY code ASC",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_err)?;

    let containers = sqlx::query_as::<_, ContainerRecord>(
        "SELECT id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                block_code, bay, row_num, tier, status, gate_in_at, gate_out_at, total_billed_usd
         FROM containers
         WHERE status = 'IN_YARD'
         ORDER BY block_code, bay, row_num, tier",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_err)?;

    let movements = sqlx::query_as::<_, YardMovement>(
        "SELECT id, container_id, container_no, move_type, from_slot, to_slot, notes, created_at
         FROM yard_movements
         ORDER BY created_at DESC
         LIMIT 35",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_err)?;

    let total_capacity: i32 = blocks.iter().map(|b| b.bays * b.rows * b.max_tiers).sum();
    let in_yard_count = containers.len() as i32;
    let reefer_count = containers.iter().filter(|c| c.cargo_type == "REEFER").count();
    let hazmat_count = containers.iter().filter(|c| c.cargo_type == "HAZMAT").count();
    let overdue_count = containers
        .iter()
        .filter(|c| {
            let dwell = (Utc::now() - c.gate_in_at).num_days().max(1);
            let free = if c.cargo_type == "DRY" { 5 } else { 3 };
            dwell > free
        })
        .count();

    let total_billed: (f64,) = sqlx::query_as("SELECT COALESCE(SUM(total_billed_usd), 0)::float8 FROM containers")
        .fetch_one(&state.pool)
        .await
        .map_err(db_err)?;

    let occupancy_pct = if total_capacity > 0 {
        ((in_yard_count as f64 / total_capacity as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    Ok(Json(YardSnapshot {
        blocks,
        containers,
        movements,
        kpi: json!({
            "inYardCount": in_yard_count,
            "totalCapacity": total_capacity,
            "occupancyPct": occupancy_pct,
            "reeferCount": reefer_count,
            "hazmatCount": hazmat_count,
            "overdueCount": overdue_count,
            "totalBilledUsd": total_billed.0
        }),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecommendReq {
    pub size_ft: i32,
    pub cargo_type: String,
    pub weight_tons: f64,
    pub expected_pickup_days: i32,
}

pub async fn recommend_slot(
    State(state): State<AppState>,
    Json(req): Json<RecommendReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let blocks = load_blocks(&state.pool).await?;
    let in_yard = load_in_yard(&state.pool).await?;

    let rec = recommend_grounding_slot(
        &blocks,
        &in_yard,
        req.size_ft,
        &req.cargo_type,
        req.weight_tons,
        req.expected_pickup_days,
    )
    .ok_or_else(|| {
        (
            StatusCode::CONFLICT,
            Json(json!({ "error": "No legal yard slot available matching physical & cargo constraints" })),
        )
    })?;

    Ok(Json(json!({ "recommendation": rec })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GateInReq {
    pub container_no: Option<String>,
    pub shipping_line: String,
    pub size_ft: i32,
    pub cargo_type: String,
    pub weight_tons: f64,
    pub expected_pickup_days: i32,
    pub preferred_slot: Option<YardSlot>,
}

pub async fn gate_in(
    State(state): State<AppState>,
    Json(req): Json<GateInReq>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    if req.size_ft != 20 && req.size_ft != 40 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "sizeFt must be 20 or 40" })),
        ));
    }

    let container_no = match req.container_no {
        Some(ref raw) if !raw.trim().is_empty() => {
            let norm = raw.trim().to_ascii_uppercase();
            if !validate_container_no(&norm) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": format!("Invalid ISO 6346 check digit for container number '{}'", norm)
                    })),
                ));
            }
            norm
        }
        _ => {
            let prefix = match req.shipping_line.to_ascii_uppercase().as_str() {
                "MAERSK" => "MSKU",
                "MSC" => "MSCU",
                "CMA CGM" => "CMAU",
                "COSCO" => "COSU",
                "ONE" => "ONEU",
                _ => "EISU",
            };
            let serial = (Utc::now().timestamp_subsec_micros() % 900_000) + 100_000;
            make_valid_container_no(prefix, serial)
        }
    };

    let blocks = load_blocks(&state.pool).await?;
    let in_yard = load_in_yard(&state.pool).await?;

    let chosen_slot = if let Some(pref) = req.preferred_slot {
        let block = blocks
            .iter()
            .find(|b| b.code == pref.block_code)
            .ok_or_else(|| (StatusCode::BAD_REQUEST, Json(json!({ "error": "Unknown yard block" }))))?;
        let mut stack: Vec<ContainerRecord> = in_yard
            .iter()
            .filter(|c| {
                c.block_code.as_deref() == Some(&pref.block_code)
                    && c.bay == Some(pref.bay)
                    && c.row_num == Some(pref.row_num)
            })
            .cloned()
            .collect();
        stack.sort_by_key(|c| c.tier.unwrap_or(0));

        let next_tier = check_stack_legality(block, &stack, req.size_ft, &req.cargo_type, req.weight_tons)
            .map_err(|msg| (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": msg }))))?;

        YardSlot {
            block_code: pref.block_code,
            bay: pref.bay,
            row_num: pref.row_num,
            tier: next_tier,
        }
    } else {
        recommend_grounding_slot(
            &blocks,
            &in_yard,
            req.size_ft,
            &req.cargo_type,
            req.weight_tons,
            req.expected_pickup_days,
        )
        .ok_or_else(|| {
            (
                StatusCode::CONFLICT,
                Json(json!({ "error": "Yard full for this cargo/size combination" })),
            )
        })?
        .slot
    };

    let id = Uuid::new_v4();
    let slot_code = chosen_slot.format_code();
    let cargo_upper = req.cargo_type.to_ascii_uppercase();

    let mut tx = state.pool.begin().await.map_err(db_err)?;
    let inserted = sqlx::query_as::<_, ContainerRecord>(
        "INSERT INTO containers
            (id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days, block_code, bay, row_num, tier, status)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'IN_YARD')
         RETURNING id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                   block_code, bay, row_num, tier, status, gate_in_at, gate_out_at, total_billed_usd",
    )
    .bind(id)
    .bind(&container_no)
    .bind(req.shipping_line.trim())
    .bind(req.size_ft)
    .bind(&cargo_upper)
    .bind(req.weight_tons)
    .bind(req.expected_pickup_days.max(1))
    .bind(&chosen_slot.block_code)
    .bind(chosen_slot.bay)
    .bind(chosen_slot.row_num)
    .bind(chosen_slot.tier)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;

    sqlx::query(
        "INSERT INTO yard_movements (id, container_id, container_no, move_type, to_slot, notes)
         VALUES ($1, $2, $3, 'GATE_IN', $4, $5)",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(&container_no)
    .bind(&slot_code)
    .bind(format!("Gate-In {}ft {} ({:.1}t) -> {}", req.size_ft, cargo_upper, req.weight_tons, slot_code))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    tx.commit().await.map_err(db_err)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({ "container": inserted, "slotCode": slot_code })),
    ))
}

pub async fn preview_gate_out(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<GateOutPlan>, (StatusCode, Json<Value>)> {
    let plan = build_gate_out_plan(&state.pool, id).await?;
    Ok(Json(plan))
}

/// Atomically executes every required RTG rehandling crane move top-down inside one SQL transaction,
/// then gates out the target container and records the final DEM/DET invoice total.
pub async fn execute_gate_out(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let plan = build_gate_out_plan(&state.pool, id).await?;

    let mut tx = state.pool.begin().await.map_err(db_err)?;

    // Step 1: Relocate every blocking upper container top-down
    for mv in &plan.shifts {
        sqlx::query(
            "UPDATE containers
             SET block_code = $1, bay = $2, row_num = $3, tier = $4
             WHERE id = $5 AND status = 'IN_YARD'",
        )
        .bind(&mv.to_slot.block_code)
        .bind(mv.to_slot.bay)
        .bind(mv.to_slot.row_num)
        .bind(mv.to_slot.tier)
        .bind(mv.container_id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

        sqlx::query(
            "INSERT INTO yard_movements (id, container_id, container_no, move_type, from_slot, to_slot, notes)
             VALUES ($1, $2, $3, 'SHIFT', $4, $5, $6)",
        )
        .bind(Uuid::new_v4())
        .bind(mv.container_id)
        .bind(&mv.container_no)
        .bind(&mv.from_code)
        .bind(&mv.to_code)
        .bind(format!("Rehandling step #{} to unblock {}", mv.step, plan.target_container.container_no))
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }

    // Step 2: Gate out target container & store DEM/DET invoice total
    let from_code = YardSlot {
        block_code: plan.target_container.block_code.clone().unwrap_or_default(),
        bay: plan.target_container.bay.unwrap_or(0),
        row_num: plan.target_container.row_num.unwrap_or(0),
        tier: plan.target_container.tier.unwrap_or(0),
    }
    .format_code();

    sqlx::query(
        "UPDATE containers
         SET status = 'GATED_OUT',
             block_code = NULL, bay = NULL, row_num = NULL, tier = NULL,
             gate_out_at = NOW(),
             total_billed_usd = $1
         WHERE id = $2",
    )
    .bind(plan.billing.total_usd)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    sqlx::query(
        "INSERT INTO yard_movements (id, container_id, container_no, move_type, from_slot, notes)
         VALUES ($1, $2, $3, 'GATE_OUT', $4, $5)",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(&plan.target_container.container_no)
    .bind(&from_code)
    .bind(format!(
        "Gate-Out complete ({} shifts) · DEM/DET billed: ${:.2}",
        plan.shifts.len(),
        plan.billing.total_usd
    ))
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    tx.commit().await.map_err(db_err)?;

    Ok(Json(json!({
        "gatedOut": true,
        "containerNo": plan.target_container.container_no,
        "shiftsExecuted": plan.shifts.len(),
        "shifts": plan.shifts,
        "billing": plan.billing
    })))
}

async fn build_gate_out_plan(pool: &PgPool, id: Uuid) -> Result<GateOutPlan, (StatusCode, Json<Value>)> {
    let target = sqlx::query_as::<_, ContainerRecord>(
        "SELECT id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                block_code, bay, row_num, tier, status, gate_in_at, gate_out_at, total_billed_usd
         FROM containers WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?
    .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({ "error": "Container not found" }))))?;

    if target.status != "IN_YARD" {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Container has already been gated out" })),
        ));
    }

    let blocks = load_blocks(pool).await?;
    let in_yard = load_in_yard(pool).await?;
    let shifts = plan_rehandling_moves(&blocks, &in_yard, &target)
        .map_err(|msg| (StatusCode::CONFLICT, Json(json!({ "error": msg }))))?;

    let dwell_days = (Utc::now() - target.gate_in_at).num_days().max(1) as i32;
    let billing = calculate_demdet(target.size_ft, &target.cargo_type, dwell_days, shifts.len());

    Ok(GateOutPlan {
        blocking_count: shifts.len(),
        target_container: target,
        shifts,
        billing,
    })
}

async fn load_blocks(pool: &PgPool) -> Result<Vec<YardBlock>, (StatusCode, Json<Value>)> {
    sqlx::query_as::<_, YardBlock>(
        "SELECT code, name, bays, rows, max_tiers, has_reefer_plugs, allow_hazmat FROM yard_blocks ORDER BY code ASC",
    )
    .fetch_all(pool)
    .await
    .map_err(db_err)
}

async fn load_in_yard(pool: &PgPool) -> Result<Vec<ContainerRecord>, (StatusCode, Json<Value>)> {
    sqlx::query_as::<_, ContainerRecord>(
        "SELECT id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                block_code, bay, row_num, tier, status, gate_in_at, gate_out_at, total_billed_usd
         FROM containers WHERE status = 'IN_YARD'",
    )
    .fetch_all(pool)
    .await
    .map_err(db_err)
}

fn db_err(err: sqlx::Error) -> (StatusCode, Json<Value>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": err.to_string() })),
    )
}

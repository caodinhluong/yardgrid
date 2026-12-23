use std::{convert::Infallible, time::Duration};

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
    Json,
};
use chrono::Utc;
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{Executor, PgPool, Postgres};
use tokio::sync::broadcast;
use tokio_stream::{wrappers::BroadcastStream, Stream, StreamExt};
use uuid::Uuid;

use crate::{
    auth::{require_role, sign_jwt, verify_password, AuthUser, Role},
    engine::{
        csv_export::{export_manifest_csv, export_movements_csv},
        demdet::calculate_demdet,
        housekeeping::{detect_inverted_stacks, plan_housekeeping_moves},
        iso6346::{make_valid_container_no, validate_container_no},
        optimizer::{
            check_stack_legality, plan_rehandling_moves, recommend_grounding_slot,
            validate_manual_relocate,
        },
        reefer::evaluate_reefer_reading,
    },
    models::{
        AuditLogEntry, ContainerRecord, GateOutPlan, HousekeepingPlan, ReeferReading, UserProfile,
        UserRow, YardBlock, YardEvent, YardMovement, YardSlot,
    },
};

/// Single PostgreSQL transaction-scoped advisory lock key serializing physical yard mutations
/// (Gate-In, Manual Relocate, Atomic Rehandling Gate-Out, and Housekeeping Pre-Marshaling)
/// so concurrent terminal operators NEVER race on slot occupancy or stacking physics.
const YARD_OPS_ADVISORY_LOCK: i64 = 7_927_347_101;

pub type ApiError = (StatusCode, Json<Value>);

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jwt_secret: String,
    pub events_tx: broadcast::Sender<YardEvent>,
}

impl AppState {
    pub fn emit_event(
        &self,
        event_type: &str,
        entity_id: Option<String>,
        summary: impl Into<String>,
        actor: &str,
    ) {
        let _ = self.events_tx.send(YardEvent {
            event_type: event_type.to_string(),
            entity_id,
            summary: summary.into(),
            actor: actor.to_string(),
            timestamp: Utc::now(),
        });
    }
}

pub async fn health(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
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
        "version": "2.0.0",
        "runtime": "rust-axum",
        "containersInYard": cnt.0,
        "timestamp": Utc::now().to_rfc3339()
    })))
}

// ---------------------------------------------------------------------------
// Auth & RBAC
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginReq {
    pub email: String,
    pub password: String,
}

pub async fn login(
    State(state): State<AppState>,
    Json(req): Json<LoginReq>,
) -> Result<Json<Value>, ApiError> {
    let email = req.email.trim().to_ascii_lowercase();
    let user = sqlx::query_as::<_, UserRow>(
        "SELECT id, email, full_name, role, password_hash FROM users WHERE LOWER(email) = $1",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await
    .map_err(db_err)?
    .ok_or_else(|| {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Invalid email or password" })),
        )
    })?;

    if !verify_password(&req.password, &user.password_hash) {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Invalid email or password" })),
        ));
    }

    let role = Role::from_str_role(&user.role).unwrap_or(Role::Viewer);
    let token = sign_jwt(user.id, &user.email, &user.full_name, role, &state.jwt_secret).map_err(
        |e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e })),
            )
        },
    )?;

    Ok(Json(json!({
        "token": token,
        "user": UserProfile {
            id: user.id,
            email: user.email,
            full_name: user.full_name,
            role: user.role,
        }
    })))
}

pub async fn get_me(user: AuthUser) -> Json<UserProfile> {
    Json(UserProfile {
        id: user.id,
        email: user.email,
        full_name: user.full_name,
        role: user.role.as_str().to_string(),
    })
}

// ---------------------------------------------------------------------------
// Yard Snapshot & Slot Optimizer
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YardSnapshot {
    pub blocks: Vec<YardBlock>,
    pub containers: Vec<ContainerRecord>,
    pub gated_out_containers: Vec<ContainerRecord>,
    pub movements: Vec<YardMovement>,
    pub kpi: Value,
}

pub async fn get_yard_snapshot(
    _user: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<YardSnapshot>, ApiError> {
    let blocks = load_blocks(&state.pool).await?;
    let containers = load_in_yard(&state.pool).await?;

    let gated_out_containers = sqlx::query_as::<_, ContainerRecord>(
        "SELECT id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                block_code, bay, row_num, tier, status, on_hold, hold_reason, reefer_setpoint_c,
                last_temp_c, temp_alert, gate_in_at, gate_out_at, total_billed_usd
         FROM containers
         WHERE status = 'GATED_OUT'
         ORDER BY gate_out_at DESC NULLS LAST
         LIMIT 25",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_err)?;

    let movements = sqlx::query_as::<_, YardMovement>(
        "SELECT id, container_id, container_no, move_type, from_slot, to_slot, notes, actor_email, created_at
         FROM yard_movements
         ORDER BY created_at DESC
         LIMIT 60",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_err)?;

    let total_capacity: i32 = blocks.iter().map(|b| b.bays * b.rows * b.max_tiers).sum();
    let in_yard_count = containers.len() as i32;
    let reefer_count = containers
        .iter()
        .filter(|c| c.cargo_type == "REEFER")
        .count();
    let hazmat_count = containers
        .iter()
        .filter(|c| c.cargo_type == "HAZMAT")
        .count();
    let on_hold_count = containers.iter().filter(|c| c.on_hold).count();
    let reefer_alert_count = containers
        .iter()
        .filter(|c| c.cargo_type == "REEFER" && c.temp_alert)
        .count();
    let inverted_stack_count = detect_inverted_stacks(&containers).len();
    let overdue_count = containers
        .iter()
        .filter(|c| {
            let dwell = (Utc::now() - c.gate_in_at).num_days().max(1);
            let free = if c.cargo_type == "DRY" { 5 } else { 3 };
            dwell > free
        })
        .count();

    let total_billed: (f64,) =
        sqlx::query_as("SELECT COALESCE(SUM(total_billed_usd), 0)::float8 FROM containers")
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
        gated_out_containers,
        movements,
        kpi: json!({
            "inYardCount": in_yard_count,
            "totalCapacity": total_capacity,
            "occupancyPct": occupancy_pct,
            "reeferCount": reefer_count,
            "hazmatCount": hazmat_count,
            "overdueCount": overdue_count,
            "onHoldCount": on_hold_count,
            "reeferAlertCount": reefer_alert_count,
            "invertedStackCount": inverted_stack_count,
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
    _user: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<RecommendReq>,
) -> Result<Json<Value>, ApiError> {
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

// ---------------------------------------------------------------------------
// Gate-In (Serialized under pg_advisory_xact_lock)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GateInReq {
    pub container_no: Option<String>,
    pub shipping_line: String,
    pub size_ft: i32,
    pub cargo_type: String,
    pub weight_tons: f64,
    pub expected_pickup_days: i32,
    pub reefer_setpoint_c: Option<f64>,
    pub preferred_slot: Option<YardSlot>,
}

pub async fn gate_in(
    user: AuthUser,
    State(state): State<AppState>,
    Json(req): Json<GateInReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_role(&user, Role::CraneOperator)?;

    if req.size_ft != 20 && req.size_ft != 40 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "sizeFt must be 20 or 40" })),
        ));
    }
    if req.weight_tons <= 0.0 || req.weight_tons > 40.0 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "weightTons must be between 0.1 and 40.0" })),
        ));
    }

    let cargo_upper = req.cargo_type.trim().to_ascii_uppercase();
    if !matches!(cargo_upper.as_str(), "DRY" | "REEFER" | "HAZMAT") {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "cargoType must be DRY, REEFER, or HAZMAT" })),
        ));
    }

    let explicit_no = match req.container_no {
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
            Some(norm)
        }
        _ => None,
    };

    // Acquire transaction + advisory lock BEFORE reading in-yard state or computing slot!
    let mut tx = state.pool.begin().await.map_err(db_err)?;
    acquire_yard_lock(&mut *tx).await?;

    let blocks = load_blocks(&mut *tx).await?;
    let in_yard = load_in_yard(&mut *tx).await?;

    let container_no = if let Some(norm) = explicit_no {
        if in_yard.iter().any(|c| c.container_no == norm) {
            return Err((
                StatusCode::CONFLICT,
                Json(json!({
                    "error": format!("Container {} is already active IN_YARD", norm)
                })),
            ));
        }
        norm
    } else {
        let prefix = match req.shipping_line.to_ascii_uppercase().as_str() {
            "MAERSK" => "MSKU",
            "MSC" => "MSCU",
            "CMA CGM" => "CMAU",
            "COSCO" => "COSU",
            "ONE" => "ONEU",
            "HAPAG-LLOYD" => "HLXU",
            _ => "EISU",
        };
        let mut candidate = String::new();
        for _ in 0..32 {
            let serial: u32 = rand::thread_rng().gen_range(100_000..999_999);
            let no = make_valid_container_no(prefix, serial);
            if !in_yard.iter().any(|c| c.container_no == no) {
                candidate = no;
                break;
            }
        }
        if candidate.is_empty() {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "Failed to generate unique ISO 6346 container number" })),
            ));
        }
        candidate
    };

    let chosen_slot = if let Some(pref) = req.preferred_slot {
        let block = blocks
            .iter()
            .find(|b| b.code.eq_ignore_ascii_case(&pref.block_code))
            .ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "Unknown yard block" })),
                )
            })?;
        if pref.bay < 1 || pref.bay > block.bays || pref.row_num < 1 || pref.row_num > block.rows {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Preferred slot bay/row out of bounds" })),
            ));
        }
        let mut stack: Vec<ContainerRecord> = in_yard
            .iter()
            .filter(|c| {
                c.block_code.as_deref() == Some(block.code.as_str())
                    && c.bay == Some(pref.bay)
                    && c.row_num == Some(pref.row_num)
            })
            .cloned()
            .collect();
        stack.sort_by_key(|c| c.tier.unwrap_or(0));

        let next_tier =
            check_stack_legality(block, &stack, req.size_ft, &cargo_upper, req.weight_tons)
                .map_err(|msg| {
                    (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        Json(json!({ "error": msg })),
                    )
                })?;

        YardSlot {
            block_code: block.code.clone(),
            bay: pref.bay,
            row_num: pref.row_num,
            tier: next_tier,
        }
    } else {
        recommend_grounding_slot(
            &blocks,
            &in_yard,
            req.size_ft,
            &cargo_upper,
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
    let setpoint = if cargo_upper == "REEFER" {
        Some(req.reefer_setpoint_c.unwrap_or(-18.0))
    } else {
        None
    };

    let inserted = sqlx::query_as::<_, ContainerRecord>(
        "INSERT INTO containers
            (id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
             block_code, bay, row_num, tier, status, reefer_setpoint_c, last_temp_c, temp_alert)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'IN_YARD', $12, $12, FALSE)
         RETURNING id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                   block_code, bay, row_num, tier, status, on_hold, hold_reason, reefer_setpoint_c,
                   last_temp_c, temp_alert, gate_in_at, gate_out_at, total_billed_usd",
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
    .bind(setpoint)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;

    sqlx::query(
        "INSERT INTO yard_movements (id, container_id, container_no, move_type, to_slot, notes, actor_email)
         VALUES ($1, $2, $3, 'GATE_IN', $4, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(&container_no)
    .bind(&slot_code)
    .bind(format!(
        "Gate-In {}ft {} ({:.1}t) -> {}",
        req.size_ft, cargo_upper, req.weight_tons, slot_code
    ))
    .bind(&user.email)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    write_audit(
        &mut *tx,
        &user,
        "GATE_IN",
        Some(container_no.clone()),
        format!("Grounded {} at {}", container_no, slot_code),
    )
    .await?;

    tx.commit().await.map_err(db_err)?;

    state.emit_event(
        "GATE_IN",
        Some(id.to_string()),
        format!("Grounded {} at {}", container_no, slot_code),
        &user.email,
    );

    Ok((
        StatusCode::CREATED,
        Json(json!({ "container": inserted, "slotCode": slot_code })),
    ))
}

// ---------------------------------------------------------------------------
// Manual RTG Crane Relocate (Top-of-Stack Only, Serialized)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelocateReq {
    pub block_code: String,
    pub bay: i32,
    pub row_num: i32,
    pub notes: Option<String>,
}

pub async fn relocate_container(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<RelocateReq>,
) -> Result<Json<Value>, ApiError> {
    require_role(&user, Role::CraneOperator)?;

    let mut tx = state.pool.begin().await.map_err(db_err)?;
    acquire_yard_lock(&mut *tx).await?;

    let target = load_container_by_id(&mut *tx, id).await?;
    let blocks = load_blocks(&mut *tx).await?;
    let in_yard = load_in_yard(&mut *tx).await?;

    let to_slot = validate_manual_relocate(
        &blocks,
        &in_yard,
        &target,
        &req.block_code,
        req.bay,
        req.row_num,
    )
    .map_err(|msg| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": msg })),
        )
    })?;

    let from_code = YardSlot {
        block_code: target.block_code.clone().unwrap_or_default(),
        bay: target.bay.unwrap_or(0),
        row_num: target.row_num.unwrap_or(0),
        tier: target.tier.unwrap_or(0),
    }
    .format_code();
    let to_code = to_slot.format_code();

    let updated = sqlx::query_as::<_, ContainerRecord>(
        "UPDATE containers
         SET block_code = $1, bay = $2, row_num = $3, tier = $4
         WHERE id = $5 AND status = 'IN_YARD'
         RETURNING id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                   block_code, bay, row_num, tier, status, on_hold, hold_reason, reefer_setpoint_c,
                   last_temp_c, temp_alert, gate_in_at, gate_out_at, total_billed_usd",
    )
    .bind(&to_slot.block_code)
    .bind(to_slot.bay)
    .bind(to_slot.row_num)
    .bind(to_slot.tier)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;

    let move_notes = req
        .notes
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("Manual RTG relocate {} -> {}", from_code, to_code));

    sqlx::query(
        "INSERT INTO yard_movements (id, container_id, container_no, move_type, from_slot, to_slot, notes, actor_email)
         VALUES ($1, $2, $3, 'RELOCATE', $4, $5, $6, $7)",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(&target.container_no)
    .bind(&from_code)
    .bind(&to_code)
    .bind(&move_notes)
    .bind(&user.email)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    write_audit(
        &mut *tx,
        &user,
        "RELOCATE",
        Some(target.container_no.clone()),
        format!("Relocated {} from {} to {}", target.container_no, from_code, to_code),
    )
    .await?;

    tx.commit().await.map_err(db_err)?;

    state.emit_event(
        "RELOCATE",
        Some(id.to_string()),
        format!("Relocated {} {} -> {}", target.container_no, from_code, to_code),
        &user.email,
    );

    Ok(Json(json!({
        "container": updated,
        "fromSlot": from_code,
        "toSlot": to_code
    })))
}

// ---------------------------------------------------------------------------
// Customs / Inspection Hold (YARD_PLANNER only)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoldReq {
    pub on_hold: bool,
    pub reason: Option<String>,
}

pub async fn set_container_hold(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<HoldReq>,
) -> Result<Json<Value>, ApiError> {
    require_role(&user, Role::YardPlanner)?;

    let mut tx = state.pool.begin().await.map_err(db_err)?;
    acquire_yard_lock(&mut *tx).await?;

    let target = load_container_by_id(&mut *tx, id).await?;
    if target.status != "IN_YARD" {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({ "error": "Cannot modify Customs Hold on a gated-out container" })),
        ));
    }

    let hold_reason = if req.on_hold {
        let r = req
            .reason
            .unwrap_or_else(|| "Customs Inspection Hold".to_string());
        let trimmed = r.trim();
        Some(if trimmed.is_empty() {
            "Customs Inspection Hold".to_string()
        } else {
            trimmed.to_string()
        })
    } else {
        None
    };

    let updated = sqlx::query_as::<_, ContainerRecord>(
        "UPDATE containers
         SET on_hold = $1, hold_reason = $2
         WHERE id = $3
         RETURNING id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                   block_code, bay, row_num, tier, status, on_hold, hold_reason, reefer_setpoint_c,
                   last_temp_c, temp_alert, gate_in_at, gate_out_at, total_billed_usd",
    )
    .bind(req.on_hold)
    .bind(&hold_reason)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;

    let action = if req.on_hold {
        "CUSTOMS_HOLD_PLACED"
    } else {
        "CUSTOMS_HOLD_RELEASED"
    };
    let summary = if req.on_hold {
        format!(
            "Placed Customs Hold on {}: {}",
            target.container_no,
            hold_reason.as_deref().unwrap_or("Customs Hold")
        )
    } else {
        format!("Released Customs Hold on {}", target.container_no)
    };

    write_audit(&mut *tx, &user, action, Some(target.container_no.clone()), summary.clone()).await?;
    tx.commit().await.map_err(db_err)?;

    state.emit_event("HOLD_CHANGED", Some(id.to_string()), summary, &user.email);

    Ok(Json(json!({ "container": updated })))
}

// ---------------------------------------------------------------------------
// Gate-Out Preview & Atomic Rehandling Execution (Serialized)
// ---------------------------------------------------------------------------

pub async fn preview_gate_out(
    _user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<GateOutPlan>, ApiError> {
    let plan = build_gate_out_plan(&state.pool, id).await?;
    Ok(Json(plan))
}

/// Atomically executes every required RTG rehandling crane move top-down inside ONE advisory-locked
/// PostgreSQL transaction, then gates out the target container and records the final DEM/DET total.
pub async fn execute_gate_out(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_role(&user, Role::CraneOperator)?;

    let mut tx = state.pool.begin().await.map_err(db_err)?;
    acquire_yard_lock(&mut *tx).await?;

    let target = load_container_by_id(&mut *tx, id).await?;
    if target.status != "IN_YARD" {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({ "error": "Container has already been gated out" })),
        ));
    }
    if target.on_hold {
        return Err((
            StatusCode::LOCKED,
            Json(json!({
                "error": format!(
                    "Gate-Out blocked by active Customs Hold: {}",
                    target.hold_reason.as_deref().unwrap_or("Customs Inspection")
                )
            })),
        ));
    }

    let blocks = load_blocks(&mut *tx).await?;
    let in_yard = load_in_yard(&mut *tx).await?;
    let shifts = plan_rehandling_moves(&blocks, &in_yard, &target)
        .map_err(|msg| (StatusCode::CONFLICT, Json(json!({ "error": msg }))))?;

    let dwell_days = (Utc::now() - target.gate_in_at).num_days().max(1) as i32;
    let billing = calculate_demdet(target.size_ft, &target.cargo_type, dwell_days, shifts.len());

    // Step 1: Relocate every blocking upper container top-down
    for mv in &shifts {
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
            "INSERT INTO yard_movements (id, container_id, container_no, move_type, from_slot, to_slot, notes, actor_email)
             VALUES ($1, $2, $3, 'SHIFT', $4, $5, $6, $7)",
        )
        .bind(Uuid::new_v4())
        .bind(mv.container_id)
        .bind(&mv.container_no)
        .bind(&mv.from_code)
        .bind(&mv.to_code)
        .bind(format!(
            "Rehandling step #{} to unblock {}",
            mv.step, target.container_no
        ))
        .bind(&user.email)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }

    // Step 2: Gate out target container & store DEM/DET invoice total
    let from_code = YardSlot {
        block_code: target.block_code.clone().unwrap_or_default(),
        bay: target.bay.unwrap_or(0),
        row_num: target.row_num.unwrap_or(0),
        tier: target.tier.unwrap_or(0),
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
    .bind(billing.total_usd)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    sqlx::query(
        "INSERT INTO yard_movements (id, container_id, container_no, move_type, from_slot, notes, actor_email)
         VALUES ($1, $2, $3, 'GATE_OUT', $4, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(&target.container_no)
    .bind(&from_code)
    .bind(format!(
        "Gate-Out complete ({} shifts) · DEM/DET billed: ${:.2}",
        shifts.len(),
        billing.total_usd
    ))
    .bind(&user.email)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;

    write_audit(
        &mut *tx,
        &user,
        "GATE_OUT",
        Some(target.container_no.clone()),
        format!(
            "Gated out {} from {} ({} shifts, ${:.2})",
            target.container_no,
            from_code,
            shifts.len(),
            billing.total_usd
        ),
    )
    .await?;

    tx.commit().await.map_err(db_err)?;

    state.emit_event(
        "GATE_OUT",
        Some(id.to_string()),
        format!(
            "Gated out {} ({} shifts, ${:.2})",
            target.container_no,
            shifts.len(),
            billing.total_usd
        ),
        &user.email,
    );

    Ok(Json(json!({
        "gatedOut": true,
        "containerNo": target.container_no,
        "shiftsExecuted": shifts.len(),
        "shifts": shifts,
        "billing": billing
    })))
}

// ---------------------------------------------------------------------------
// Reefer Telemetry & Excursion Alerts
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReeferLogReq {
    pub temp_c: f64,
    pub power_ok: Option<bool>,
}

pub async fn record_reefer_log(
    user: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(req): Json<ReeferLogReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_role(&user, Role::CraneOperator)?;

    let mut tx = state.pool.begin().await.map_err(db_err)?;
    let target = load_container_by_id(&mut *tx, id).await?;

    if target.status != "IN_YARD" {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({ "error": "Cannot log reefer telemetry for gated-out container" })),
        ));
    }
    if target.cargo_type != "REEFER" {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": "Telemetry readings only apply to REEFER containers" })),
        ));
    }

    let setpoint = target.reefer_setpoint_c.unwrap_or(-18.0);
    let power_ok = req.power_ok.unwrap_or(true);
    let eval = evaluate_reefer_reading(setpoint, req.temp_c, power_ok);

    let reading = sqlx::query_as::<_, ReeferReading>(
        "INSERT INTO reefer_readings
            (id, container_id, container_no, temp_c, setpoint_c, power_ok, is_excursion, severity, recorded_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
         RETURNING id, container_id, container_no, temp_c, setpoint_c, power_ok, is_excursion, severity, recorded_by, recorded_at",
    )
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(&target.container_no)
    .bind(req.temp_c)
    .bind(setpoint)
    .bind(power_ok)
    .bind(eval.is_excursion)
    .bind(&eval.severity)
    .bind(&user.email)
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;

    sqlx::query("UPDATE containers SET last_temp_c = $1, temp_alert = $2 WHERE id = $3")
        .bind(req.temp_c)
        .bind(eval.is_excursion)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;

    let summary = format!(
        "Reefer {} logged {:.1}°C (setpoint {:.1}°C, power_ok={}, {})",
        target.container_no, req.temp_c, setpoint, power_ok, eval.severity
    );
    write_audit(
        &mut *tx,
        &user,
        if eval.is_excursion {
            "REEFER_EXCURSION"
        } else {
            "REEFER_LOG"
        },
        Some(target.container_no.clone()),
        summary.clone(),
    )
    .await?;

    tx.commit().await.map_err(db_err)?;

    state.emit_event(
        if eval.is_excursion {
            "REEFER_ALERT"
        } else {
            "REEFER_LOG"
        },
        Some(id.to_string()),
        summary,
        &user.email,
    );

    Ok((
        StatusCode::CREATED,
        Json(json!({ "reading": reading, "evaluation": eval })),
    ))
}

pub async fn list_reefer_readings(
    _user: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let readings = sqlx::query_as::<_, ReeferReading>(
        "SELECT id, container_id, container_no, temp_c, setpoint_c, power_ok, is_excursion, severity, recorded_by, recorded_at
         FROM reefer_readings
         ORDER BY recorded_at DESC
         LIMIT 50",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_err)?;

    Ok(Json(json!({ "readings": readings })))
}

// ---------------------------------------------------------------------------
// Yard Housekeeping / Pre-Marshaling Optimizer
// ---------------------------------------------------------------------------

pub async fn preview_housekeeping(
    _user: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<HousekeepingPlan>, ApiError> {
    let blocks = load_blocks(&state.pool).await?;
    let in_yard = load_in_yard(&state.pool).await?;
    let plan = plan_housekeeping_moves(&blocks, &in_yard, 20);
    Ok(Json(plan))
}

pub async fn execute_housekeeping(
    user: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    require_role(&user, Role::YardPlanner)?;

    let mut tx = state.pool.begin().await.map_err(db_err)?;
    acquire_yard_lock(&mut *tx).await?;

    let blocks = load_blocks(&mut *tx).await?;
    let in_yard = load_in_yard(&mut *tx).await?;
    let plan = plan_housekeeping_moves(&blocks, &in_yard, 20);

    for mv in &plan.moves {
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
            "INSERT INTO yard_movements (id, container_id, container_no, move_type, from_slot, to_slot, notes, actor_email)
             VALUES ($1, $2, $3, 'SHIFT', $4, $5, $6, $7)",
        )
        .bind(Uuid::new_v4())
        .bind(mv.container_id)
        .bind(&mv.container_no)
        .bind(&mv.from_code)
        .bind(&mv.to_code)
        .bind(format!("Pre-marshaling housekeeping #{}", mv.step))
        .bind(&user.email)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    }

    let summary = format!(
        "Executed housekeeping pre-marshaling: {} crane moves, {} future rehandles prevented",
        plan.moves.len(),
        plan.rehandles_prevented
    );
    write_audit(&mut *tx, &user, "HOUSEKEEPING_EXECUTED", None, summary.clone()).await?;
    tx.commit().await.map_err(db_err)?;

    state.emit_event("HOUSEKEEPING", None, summary, &user.email);

    Ok(Json(json!({
        "executed": true,
        "movesExecuted": plan.moves.len(),
        "rehandlesPrevented": plan.rehandles_prevented,
        "moves": plan.moves
    })))
}

// ---------------------------------------------------------------------------
// Governance Audit Log & RFC 4180 CSV Exports
// ---------------------------------------------------------------------------

pub async fn get_audit_logs(
    user: AuthUser,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    require_role(&user, Role::YardPlanner)?;
    let logs = sqlx::query_as::<_, AuditLogEntry>(
        "SELECT id, actor_email, actor_role, action, entity_id, summary, created_at
         FROM audit_logs
         ORDER BY created_at DESC
         LIMIT 100",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_err)?;

    Ok(Json(json!({ "logs": logs })))
}

pub async fn export_manifest_csv_handler(
    _user: AuthUser,
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let containers = load_in_yard(&state.pool).await?;
    let csv = export_manifest_csv(&containers);
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"yardgrid-manifest.csv\"",
            ),
        ],
        csv,
    ))
}

pub async fn export_movements_csv_handler(
    _user: AuthUser,
    State(state): State<AppState>,
) -> Result<impl IntoResponse, ApiError> {
    let movements = sqlx::query_as::<_, YardMovement>(
        "SELECT id, container_id, container_no, move_type, from_slot, to_slot, notes, actor_email, created_at
         FROM yard_movements
         ORDER BY created_at DESC
         LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(db_err)?;

    let csv = export_movements_csv(&movements);
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"yardgrid-movements.csv\"",
            ),
        ],
        csv,
    ))
}

// ---------------------------------------------------------------------------
// Live Real-Time SSE Stream
// ---------------------------------------------------------------------------

pub async fn events_stream(
    user: AuthUser,
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.events_tx.subscribe();
    let initial = tokio_stream::once(Ok::<Event, Infallible>(
        Event::default().event("connected").data(
            json!({
                "status": "connected",
                "user": user.email,
                "role": user.role.as_str()
            })
            .to_string(),
        ),
    ));

    let updates = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => {
            let payload = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".to_string());
            Some(Ok::<Event, Infallible>(
                Event::default().event("yard_event").data(payload),
            ))
        }
        Err(_) => None,
    });

    let stream = initial.chain(updates);
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    )
}

// ---------------------------------------------------------------------------
// Shared Transactional Helpers
// ---------------------------------------------------------------------------

async fn acquire_yard_lock<'e, E>(executor: E) -> Result<(), ApiError>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(YARD_OPS_ADVISORY_LOCK)
        .execute(executor)
        .await
        .map_err(db_err)?;
    Ok(())
}

async fn write_audit<'e, E>(
    executor: E,
    user: &AuthUser,
    action: &str,
    entity_id: Option<String>,
    summary: String,
) -> Result<(), ApiError>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query(
        "INSERT INTO audit_logs (id, actor_email, actor_role, action, entity_id, summary)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::new_v4())
    .bind(&user.email)
    .bind(user.role.as_str())
    .bind(action)
    .bind(entity_id)
    .bind(summary)
    .execute(executor)
    .await
    .map_err(db_err)?;
    Ok(())
}

async fn build_gate_out_plan(pool: &PgPool, id: Uuid) -> Result<GateOutPlan, ApiError> {
    let target = load_container_by_id(pool, id).await?;
    if target.status != "IN_YARD" {
        return Err((
            StatusCode::CONFLICT,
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
        blocked_by_hold: target.on_hold,
        hold_reason: target.hold_reason.clone(),
        blocking_count: shifts.len(),
        target_container: target,
        shifts,
        billing,
    })
}

async fn load_container_by_id<'e, E>(executor: E, id: Uuid) -> Result<ContainerRecord, ApiError>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query_as::<_, ContainerRecord>(
        "SELECT id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                block_code, bay, row_num, tier, status, on_hold, hold_reason, reefer_setpoint_c,
                last_temp_c, temp_alert, gate_in_at, gate_out_at, total_billed_usd
         FROM containers WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(executor)
    .await
    .map_err(db_err)?
    .ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Container not found" })),
        )
    })
}

async fn load_blocks<'e, E>(executor: E) -> Result<Vec<YardBlock>, ApiError>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query_as::<_, YardBlock>(
        "SELECT code, name, bays, rows, max_tiers, has_reefer_plugs, allow_hazmat FROM yard_blocks ORDER BY code ASC",
    )
    .fetch_all(executor)
    .await
    .map_err(db_err)
}

async fn load_in_yard<'e, E>(executor: E) -> Result<Vec<ContainerRecord>, ApiError>
where
    E: Executor<'e, Database = Postgres>,
{
    sqlx::query_as::<_, ContainerRecord>(
        "SELECT id, container_no, shipping_line, size_ft, cargo_type, weight_tons, expected_pickup_days,
                block_code, bay, row_num, tier, status, on_hold, hold_reason, reefer_setpoint_c,
                last_temp_c, temp_alert, gate_in_at, gate_out_at, total_billed_usd
         FROM containers
         WHERE status = 'IN_YARD'
         ORDER BY block_code, bay, row_num, tier",
    )
    .fetch_all(executor)
    .await
    .map_err(db_err)
}

fn db_err(err: sqlx::Error) -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": err.to_string() })),
    )
}

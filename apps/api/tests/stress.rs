mod common;

use std::collections::HashSet;

use axum::http::{Method, StatusCode};
use serde_json::json;
use tokio::task::JoinSet;

use common::{login_as, send_json, setup_clean_app, DB_TEST_GUARD};

/// Stress Test 1: 16 simultaneous Gate-In requests competing for the exact same optimal Block A slots.
/// Verifies PostgreSQL `pg_advisory_xact_lock` serializes all slot computations inside transactions:
/// - 16/16 succeed (201 Created), ZERO 500s
/// - 16 strictly distinct legal (block, bay, row, tier) slot coordinates assigned
/// - Database active container count increases by exact 16 with zero constraint violations
#[tokio::test]
async fn concurrent_16_way_gate_in_storm_has_zero_slot_races_or_500s() {
    let _guard = DB_TEST_GUARD.lock().await;
    let (app, _, pool) = setup_clean_app().await;
    let crane_jwt = login_as(&app, "crane@haiphong-icd.vn", "Crane@2026").await;

    let before: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM containers WHERE status = 'IN_YARD'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let mut set = JoinSet::new();
    for i in 0..16 {
        let app_clone = app.clone();
        let jwt = crane_jwt.clone();
        set.spawn(async move {
            send_json(
                &app_clone,
                Method::POST,
                "/v1/containers/gate-in",
                Some(&jwt),
                Some(json!({
                    "shippingLine": if i % 2 == 0 { "MAERSK" } else { "MSC" },
                    "sizeFt": 40,
                    "cargoType": "DRY",
                    "weightTons": 20.0,
                    "expectedPickupDays": 2
                })),
            )
            .await
        });
    }

    let mut created = 0usize;
    let mut server_errors = 0usize;
    let mut assigned_slots = HashSet::new();
    let mut assigned_nos = HashSet::new();

    while let Some(res) = set.join_next().await {
        let (status, body) = res.unwrap();
        if status == StatusCode::CREATED {
            created += 1;
            assigned_slots.insert(body["slotCode"].as_str().unwrap().to_string());
            assigned_nos.insert(
                body["container"]["containerNo"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            );
        } else if status.is_server_error() {
            server_errors += 1;
        }
    }

    assert_eq!(server_errors, 0, "advisory lock must eliminate all 500 slot races");
    assert_eq!(created, 16, "all 16 concurrent Gate-Ins must succeed cleanly");
    assert_eq!(assigned_slots.len(), 16, "every concurrent Gate-In must receive a unique slot");
    assert_eq!(assigned_nos.len(), 16, "every auto-generated ISO 6346 code must be unique");

    let after: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM containers WHERE status = 'IN_YARD'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(after.0, before.0 + 16);
}

/// Stress Test 2: 10 simultaneous Gate-Out requests targeting the EXACT SAME buried Tier-1 container
/// (A-01-01-T1 with 3 upper blockers).
/// Verifies advisory-locked transaction atomicity:
/// - Exact 1 request succeeds (200 OK) executing exact 3 top-down rehandling shifts
/// - Exact 9 requests cleanly fail with 409 Conflict (ZERO 500s!)
/// - Exact 3 SHIFT rows and exact 1 GATE_OUT row persisted for this extraction
#[tokio::test]
async fn concurrent_10_way_buried_gate_out_race_allows_exact_one_winner() {
    let _guard = DB_TEST_GUARD.lock().await;
    let (app, _, pool) = setup_clean_app().await;
    let crane_jwt = login_as(&app, "crane@haiphong-icd.vn", "Crane@2026").await;

    let (_, yard) = send_json(&app, Method::GET, "/v1/yard", Some(&crane_jwt), None).await;
    let buried = yard["containers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["blockCode"] == "A" && c["bay"] == 1 && c["rowNum"] == 1 && c["tier"] == 1)
        .expect("A-01-01-T1 buried container");
    let target_id = buried["id"].as_str().unwrap().to_string();
    let target_no = buried["containerNo"].as_str().unwrap().to_string();

    let mut set = JoinSet::new();
    for _ in 0..10 {
        let app_clone = app.clone();
        let jwt = crane_jwt.clone();
        let tid = target_id.clone();
        set.spawn(async move {
            send_json(
                &app_clone,
                Method::POST,
                &format!("/v1/containers/{}/gate-out", tid),
                Some(&jwt),
                None,
            )
            .await
        });
    }

    let mut wins = 0usize;
    let mut conflicts = 0usize;
    let mut server_errors = 0usize;
    let mut shifts_executed = 0u64;

    while let Some(res) = set.join_next().await {
        let (status, body) = res.unwrap();
        match status {
            StatusCode::OK => {
                wins += 1;
                shifts_executed = body["shiftsExecuted"].as_u64().unwrap_or(0);
            }
            StatusCode::CONFLICT => {
                conflicts += 1;
            }
            s if s.is_server_error() => {
                server_errors += 1;
            }
            other => panic!("Unexpected status in buried Gate-Out race: {} ({})", other, body),
        }
    }

    assert_eq!(server_errors, 0, "zero 500 errors permitted under contention");
    assert_eq!(wins, 1, "exact one operator must win buried Gate-Out");
    assert_eq!(conflicts, 9, "other 9 concurrent operators must receive 409 Conflict");
    assert_eq!(shifts_executed, 3, "exact 3 top-down rehandling shifts executed");

    // Verify DB movement integrity: exact 3 SHIFT logs for this unblocking & exact 1 GATE_OUT
    let shift_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM yard_movements WHERE move_type = 'SHIFT' AND notes LIKE $1",
    )
    .bind(format!("%{}%", target_no))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(shift_count.0, 3);

    let gate_out_count: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM yard_movements WHERE move_type = 'GATE_OUT' AND container_no = $1",
    )
    .bind(&target_no)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(gate_out_count.0, 1);
}

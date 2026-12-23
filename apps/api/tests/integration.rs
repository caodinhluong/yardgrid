mod common;

use axum::http::{Method, StatusCode};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use common::{login_as, send_json, send_text, setup_clean_app, DB_TEST_GUARD};

#[tokio::test]
async fn health_auth_and_three_tier_rbac_matrix() {
    let _guard = DB_TEST_GUARD.lock().await;
    let (app, _, _) = setup_clean_app().await;

    // Public health endpoint works
    let (status, health) = send_json(&app, Method::GET, "/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(health["status"], "ok");
    assert_eq!(health["containersInYard"], 28);

    // Unauthenticated access to yard snapshot fails with 401
    let (unauth_status, _) = send_json(&app, Method::GET, "/v1/yard", None, None).await;
    assert_eq!(unauth_status, StatusCode::UNAUTHORIZED);

    // VIEWER can read yard, cannot Gate-In or view audit logs
    let viewer_jwt = login_as(&app, "customs@haiphong-icd.vn", "Viewer@2026").await;
    let (st_yard, yard) = send_json(&app, Method::GET, "/v1/yard", Some(&viewer_jwt), None).await;
    assert_eq!(st_yard, StatusCode::OK);
    assert_eq!(yard["kpi"]["inYardCount"], 28);

    let (st_gatein_v, _) = send_json(
        &app,
        Method::POST,
        "/v1/containers/gate-in",
        Some(&viewer_jwt),
        Some(json!({
            "shippingLine": "MAERSK",
            "sizeFt": 40,
            "cargoType": "DRY",
            "weightTons": 20.0,
            "expectedPickupDays": 3
        })),
    )
    .await;
    assert_eq!(st_gatein_v, StatusCode::FORBIDDEN);

    let (st_audit_v, _) = send_json(&app, Method::GET, "/v1/audit-logs", Some(&viewer_jwt), None).await;
    assert_eq!(st_audit_v, StatusCode::FORBIDDEN);

    // CRANE_OPERATOR can Gate-In, but CANNOT execute housekeeping or read audit logs
    let crane_jwt = login_as(&app, "crane@haiphong-icd.vn", "Crane@2026").await;
    let (st_gatein_c, _) = send_json(
        &app,
        Method::POST,
        "/v1/containers/gate-in",
        Some(&crane_jwt),
        Some(json!({
            "shippingLine": "MAERSK",
            "sizeFt": 40,
            "cargoType": "DRY",
            "weightTons": 20.0,
            "expectedPickupDays": 3
        })),
    )
    .await;
    assert_eq!(st_gatein_c, StatusCode::CREATED);

    let (st_hk_c, _) = send_json(
        &app,
        Method::POST,
        "/v1/yard/housekeeping/execute",
        Some(&crane_jwt),
        None,
    )
    .await;
    assert_eq!(st_hk_c, StatusCode::FORBIDDEN);

    // YARD_PLANNER has full access to audit logs
    let planner_jwt = login_as(&app, "planner@haiphong-icd.vn", "Planner@2026").await;
    let (st_audit_p, audit_body) =
        send_json(&app, Method::GET, "/v1/audit-logs", Some(&planner_jwt), None).await;
    assert_eq!(st_audit_p, StatusCode::OK);
    assert!(!audit_body["logs"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn gate_in_iso6346_validation_and_manual_rtg_relocate_legality() {
    let _guard = DB_TEST_GUARD.lock().await;
    let (app, _, _) = setup_clean_app().await;
    let crane_jwt = login_as(&app, "crane@haiphong-icd.vn", "Crane@2026").await;

    // Invalid ISO 6346 check digit rejected with 400
    let (bad_st, _) = send_json(
        &app,
        Method::POST,
        "/v1/containers/gate-in",
        Some(&crane_jwt),
        Some(json!({
            "containerNo": "CSQU3054384",
            "shippingLine": "COSCO",
            "sizeFt": 40,
            "cargoType": "DRY",
            "weightTons": 21.0,
            "expectedPickupDays": 2
        })),
    )
    .await;
    assert_eq!(bad_st, StatusCode::BAD_REQUEST);

    // Valid ISO 6346 accepted (201), duplicate rejected (409)
    let (ok_st, ok_body) = send_json(
        &app,
        Method::POST,
        "/v1/containers/gate-in",
        Some(&crane_jwt),
        Some(json!({
            "containerNo": "CSQU3054383",
            "shippingLine": "COSCO",
            "sizeFt": 40,
            "cargoType": "DRY",
            "weightTons": 21.0,
            "expectedPickupDays": 2
        })),
    )
    .await;
    assert_eq!(ok_st, StatusCode::CREATED);
    assert_eq!(ok_body["container"]["containerNo"], "CSQU3054383");

    let (dup_st, _) = send_json(
        &app,
        Method::POST,
        "/v1/containers/gate-in",
        Some(&crane_jwt),
        Some(json!({
            "containerNo": "CSQU3054383",
            "shippingLine": "COSCO",
            "sizeFt": 40,
            "cargoType": "DRY",
            "weightTons": 21.0,
            "expectedPickupDays": 2
        })),
    )
    .await;
    assert_eq!(dup_st, StatusCode::CONFLICT);

    // Inspect Block A Bay 1 Row 1 stack (T1 buried vs T4 top)
    let (_, yard) = send_json(&app, Method::GET, "/v1/yard", Some(&crane_jwt), None).await;
    let containers = yard["containers"].as_array().unwrap();
    let buried_t1 = containers
        .iter()
        .find(|c| c["blockCode"] == "A" && c["bay"] == 1 && c["rowNum"] == 1 && c["tier"] == 1)
        .expect("A-01-01-T1 exists");
    let top_t4 = containers
        .iter()
        .find(|c| c["blockCode"] == "A" && c["bay"] == 1 && c["rowNum"] == 1 && c["tier"] == 4)
        .expect("A-01-01-T4 exists");

    // Attempting manual relocate on buried T1 returns 422
    let (buried_st, _) = send_json(
        &app,
        Method::POST,
        &format!("/v1/containers/{}/relocate", buried_t1["id"].as_str().unwrap()),
        Some(&crane_jwt),
        Some(json!({ "blockCode": "A", "bay": 6, "rowNum": 4 })),
    )
    .await;
    assert_eq!(buried_st, StatusCode::UNPROCESSABLE_ENTITY);

    // Relocating top-of-stack T4 to open A-06-04 succeeds (200)
    let (top_st, top_body) = send_json(
        &app,
        Method::POST,
        &format!("/v1/containers/{}/relocate", top_t4["id"].as_str().unwrap()),
        Some(&crane_jwt),
        Some(json!({ "blockCode": "A", "bay": 6, "rowNum": 4 })),
    )
    .await;
    assert_eq!(top_st, StatusCode::OK);
    assert_eq!(top_body["fromSlot"], "A-01-01-T4");
    assert_eq!(top_body["toSlot"], "A-06-04-T1");
}

#[tokio::test]
async fn customs_hold_blocks_gate_out_then_release_executes_atomic_rehandling_and_demdet() {
    let _guard = DB_TEST_GUARD.lock().await;
    let (app, _, _) = setup_clean_app().await;
    let planner_jwt = login_as(&app, "planner@haiphong-icd.vn", "Planner@2026").await;

    let (_, yard) = send_json(&app, Method::GET, "/v1/yard", Some(&planner_jwt), None).await;
    let target = yard["containers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["blockCode"] == "A" && c["bay"] == 1 && c["rowNum"] == 1 && c["tier"] == 1)
        .expect("buried A-01-01-T1");
    let target_id = target["id"].as_str().unwrap();

    // Place Customs Hold on buried Tier-1 container
    let (hold_st, hold_body) = send_json(
        &app,
        Method::POST,
        &format!("/v1/containers/{}/hold", target_id),
        Some(&planner_jwt),
        Some(json!({ "onHold": true, "reason": "Customs Valuation Audit" })),
    )
    .await;
    assert_eq!(hold_st, StatusCode::OK);
    assert_eq!(hold_body["container"]["onHold"], true);

    // Preview reports blockedByHold = true & 3 required shifts
    let (plan_st, plan) = send_json(
        &app,
        Method::GET,
        &format!("/v1/containers/{}/gate-out-plan", target_id),
        Some(&planner_jwt),
        None,
    )
    .await;
    assert_eq!(plan_st, StatusCode::OK);
    assert_eq!(plan["blockedByHold"], true);
    assert_eq!(plan["blockingCount"], 3);

    // Attempting Gate-Out while held MUST fail with 423 Locked
    let (locked_st, _) = send_json(
        &app,
        Method::POST,
        &format!("/v1/containers/{}/gate-out", target_id),
        Some(&planner_jwt),
        None,
    )
    .await;
    assert_eq!(locked_st, StatusCode::LOCKED);

    // Release Hold and execute atomic 3-shift Gate-Out
    let (rel_st, _) = send_json(
        &app,
        Method::POST,
        &format!("/v1/containers/{}/hold", target_id),
        Some(&planner_jwt),
        Some(json!({ "onHold": false })),
    )
    .await;
    assert_eq!(rel_st, StatusCode::OK);

    let (go_st, go_body) = send_json(
        &app,
        Method::POST,
        &format!("/v1/containers/{}/gate-out", target_id),
        Some(&planner_jwt),
        None,
    )
    .await;
    assert_eq!(go_st, StatusCode::OK);
    assert_eq!(go_body["gatedOut"], true);
    assert_eq!(go_body["shiftsExecuted"], 3);
    assert!(go_body["billing"]["totalUsd"].as_f64().unwrap() > 400.0);

    // Yard count dropped from 28 to 27 & totalBilledUsd updated
    let (_, yard_after) = send_json(&app, Method::GET, "/v1/yard", Some(&planner_jwt), None).await;
    assert_eq!(yard_after["kpi"]["inYardCount"], 27);
    assert!(yard_after["kpi"]["totalBilledUsd"].as_f64().unwrap() > 400.0);
}

#[tokio::test]
async fn reefer_excursion_housekeeping_premarshaling_and_csv_exports() {
    let _guard = DB_TEST_GUARD.lock().await;
    let (app, _, _) = setup_clean_app().await;
    let planner_jwt = login_as(&app, "planner@haiphong-icd.vn", "Planner@2026").await;

    let (_, yard) = send_json(&app, Method::GET, "/v1/yard", Some(&planner_jwt), None).await;
    let reefer = yard["containers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["cargoType"] == "REEFER" && c["tempAlert"] == false)
        .expect("nominal reefer");
    let reefer_id = reefer["id"].as_str().unwrap();

    // Log critical excursion (+7°C above -18°C setpoint)
    let (log_st, log_body) = send_json(
        &app,
        Method::POST,
        &format!("/v1/containers/{}/reefer-log", reefer_id),
        Some(&planner_jwt),
        Some(json!({ "tempC": -10.5, "powerOk": true })),
    )
    .await;
    assert_eq!(log_st, StatusCode::CREATED);
    assert_eq!(log_body["evaluation"]["isExcursion"], true);
    assert_eq!(log_body["evaluation"]["severity"], "CRITICAL");

    // Housekeeping pre-marshaling detects inversions and resolves them
    let (hk_plan_st, hk_plan) = send_json(
        &app,
        Method::GET,
        "/v1/yard/housekeeping/plan",
        Some(&planner_jwt),
        None,
    )
    .await;
    assert_eq!(hk_plan_st, StatusCode::OK);
    let initial_moves = hk_plan["moves"].as_array().unwrap().len();
    assert!(initial_moves > 0, "expected pre-marshaling moves in seeded yard");

    let (hk_exec_st, hk_exec) = send_json(
        &app,
        Method::POST,
        "/v1/yard/housekeeping/execute",
        Some(&planner_jwt),
        None,
    )
    .await;
    assert_eq!(hk_exec_st, StatusCode::OK);
    assert_eq!(hk_exec["movesExecuted"].as_u64().unwrap() as usize, initial_moves);
    assert!(hk_exec["rehandlesPrevented"].as_u64().unwrap() > 0);

    // Post-execution housekeeping plan should have zero remaining movable shifts
    let (_, hk_after) = send_json(
        &app,
        Method::GET,
        "/v1/yard/housekeeping/plan",
        Some(&planner_jwt),
        None,
    )
    .await;
    assert_eq!(hk_after["moves"].as_array().unwrap().len(), 0);

    // RFC 4180 CSV exports for manifest & movements
    let (m_st, m_ct, m_csv) = send_text(
        &app,
        Method::GET,
        "/v1/yard/manifest.csv",
        Some(&planner_jwt),
    )
    .await;
    assert_eq!(m_st, StatusCode::OK);
    assert!(m_ct.contains("text/csv"));
    assert!(m_csv.starts_with("container_no,shipping_line"));
    assert!(m_csv.lines().count() >= 29);

    let (mv_st, mv_ct, mv_csv) = send_text(
        &app,
        Method::GET,
        "/v1/movements.csv",
        Some(&planner_jwt),
    )
    .await;
    assert_eq!(mv_st, StatusCode::OK);
    assert!(mv_ct.contains("text/csv"));
    assert!(mv_csv.starts_with("timestamp,move_type,container_no"));
    assert!(mv_csv.contains("Pre-marshaling housekeeping"));
}

#[tokio::test]
async fn live_sse_stream_delivers_connected_and_gate_in_events_over_tcp() {
    let _guard = DB_TEST_GUARD.lock().await;
    let (app, _, _) = setup_clean_app().await;
    let planner_jwt = login_as(&app, "planner@haiphong-icd.vn", "Planner@2026").await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_app = app.clone();
    let server_handle = tokio::spawn(async move {
        axum::serve(listener, server_app).await.unwrap();
    });

    // Connect raw TCP client to SSE endpoint using ?token= query param (same as browser EventSource)
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req_raw = format!(
        "GET /v1/events/stream?token={} HTTP/1.1\r\nHost: {}\r\nAccept: text/event-stream\r\n\r\n",
        planner_jwt, addr
    );
    stream.write_all(req_raw.as_bytes()).await.unwrap();

    // Read initial HTTP 200 + event: connected frame
    let mut buf = vec![0u8; 4096];
    let n1 = tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut buf))
        .await
        .expect("timed out waiting for SSE connected")
        .unwrap();
    let chunk1 = String::from_utf8_lossy(&buf[..n1]).to_string();
    assert!(chunk1.contains("200 OK"), "got: {}", chunk1);
    assert!(chunk1.contains("text/event-stream"), "got: {}", chunk1);

    // Trigger Gate-In mutation and verify live SSE frame arrives!
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/v1/containers/gate-in",
        Some(&planner_jwt),
        Some(json!({
            "shippingLine": "EVERGREEN",
            "sizeFt": 40,
            "cargoType": "DRY",
            "weightTons": 19.5,
            "expectedPickupDays": 2
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let mut accumulated = chunk1;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    while !accumulated.contains("GATE_IN") && tokio::time::Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        if let Ok(Ok(n)) = tokio::time::timeout(rem, stream.read(&mut buf)).await {
            if n == 0 {
                break;
            }
            accumulated.push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    }
    assert!(
        accumulated.contains("event: yard_event") && accumulated.contains("GATE_IN"),
        "expected live SSE GATE_IN event, received: {}",
        accumulated
    );

    server_handle.abort();
}

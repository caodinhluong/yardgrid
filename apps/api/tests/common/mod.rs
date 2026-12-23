#![allow(dead_code)]

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use tokio::sync::{broadcast, Mutex};
use tower::ServiceExt;

use yardgrid_api::{build_router, db, handlers::AppState};

pub static DB_TEST_GUARD: Mutex<()> = Mutex::const_new(());
pub const TEST_JWT_SECRET: &str = "yardgrid-v2-integration-secret";

pub async fn setup_clean_app() -> (Router, AppState, PgPool) {
    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://yardgrid:yardgrid_dev@localhost:5437/yardgrid".to_string());

    let pool = PgPoolOptions::new()
        .max_connections(24)
        .connect(&database_url)
        .await
        .expect("Failed to connect to PostgreSQL 16 for YardGrid tests");

    db::run_migrations(&pool)
        .await
        .expect("migrations failed");

    sqlx::query(
        "TRUNCATE TABLE audit_logs, reefer_readings, yard_movements, containers, yard_blocks, users CASCADE",
    )
    .execute(&pool)
    .await
    .expect("truncate failed");

    db::seed_demo_terminal(&pool)
        .await
        .expect("seed_demo_terminal failed");

    let (events_tx, _) = broadcast::channel(256);
    let state = AppState {
        pool: pool.clone(),
        jwt_secret: TEST_JWT_SECRET.to_string(),
        events_tx,
    };
    let app = build_router(state.clone());
    (app, state, pool)
}

pub async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {}", t));
    }
    let req = if let Some(b) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };

    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let parsed = serde_json::from_slice::<Value>(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes).to_string() }));
    (status, parsed)
}

pub async fn send_text(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, String, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {}", t));
    }
    let req = builder.body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, content_type, String::from_utf8_lossy(&bytes).to_string())
}

pub async fn login_as(app: &Router, email: &str, password: &str) -> String {
    let (status, body) = send_json(
        app,
        Method::POST,
        "/v1/auth/login",
        None,
        Some(json!({ "email": email, "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "login failed: {}", body);
    body["token"].as_str().expect("missing token").to_string()
}

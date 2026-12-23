pub mod auth;
pub mod db;
pub mod engine;
pub mod handlers;
pub mod models;

use axum::{
    routing::{get, post},
    Router,
};
use tower_http::cors::{Any, CorsLayer};

use crate::handlers::AppState;

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/health", get(handlers::health))
        .route("/v1/auth/login", post(handlers::login))
        .route("/v1/auth/me", get(handlers::get_me))
        .route("/v1/yard", get(handlers::get_yard_snapshot))
        .route("/v1/yard/manifest.csv", get(handlers::export_manifest_csv_handler))
        .route("/v1/movements.csv", get(handlers::export_movements_csv_handler))
        .route("/v1/yard/housekeeping/plan", get(handlers::preview_housekeeping))
        .route(
            "/v1/yard/housekeeping/execute",
            post(handlers::execute_housekeeping),
        )
        .route(
            "/v1/containers/recommend-slot",
            post(handlers::recommend_slot),
        )
        .route("/v1/containers/gate-in", post(handlers::gate_in))
        .route(
            "/v1/containers/{id}/relocate",
            post(handlers::relocate_container),
        )
        .route("/v1/containers/{id}/hold", post(handlers::set_container_hold))
        .route(
            "/v1/containers/{id}/gate-out-plan",
            get(handlers::preview_gate_out),
        )
        .route(
            "/v1/containers/{id}/gate-out",
            post(handlers::execute_gate_out),
        )
        .route(
            "/v1/containers/{id}/reefer-log",
            post(handlers::record_reefer_log),
        )
        .route("/v1/reefer/readings", get(handlers::list_reefer_readings))
        .route("/v1/audit-logs", get(handlers::get_audit_logs))
        .route("/v1/events/stream", get(handlers::events_stream))
        .layer(cors)
        .with_state(state)
}

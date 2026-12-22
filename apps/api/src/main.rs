mod db;
mod engine;
mod handlers;
mod models;

use axum::{
    routing::{get, post},
    Router,
};
use sqlx::postgres::PgPoolOptions;
use std::env;
use tower_http::cors::{Any, CorsLayer};

use crate::handlers::AppState;

#[tokio::main]
async fn main() {
    let database_url = env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://yardgrid:yardgrid_dev@localhost:5437/yardgrid".to_string());
    let port = env::var("API_PORT").unwrap_or_else(|_| "8082".to_string());
    let auto_seed = env::var("AUTO_SEED").unwrap_or_else(|_| "true".to_string()) == "true";

    let pool = PgPoolOptions::new()
        .max_connections(12)
        .connect(&database_url)
        .await
        .expect("Failed to connect to PostgreSQL");

    db::run_migrations(&pool)
        .await
        .expect("Failed to apply YardGrid migrations");

    if auto_seed {
        db::seed_demo_terminal(&pool)
            .await
            .expect("Failed to seed Hai Phong ICD demo terminal");
    }

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/health", get(handlers::health))
        .route("/v1/yard", get(handlers::get_yard_snapshot))
        .route("/v1/containers/recommend-slot", post(handlers::recommend_slot))
        .route("/v1/containers/gate-in", post(handlers::gate_in))
        .route("/v1/containers/{id}/gate-out-plan", get(handlers::preview_gate_out))
        .route("/v1/containers/{id}/gate-out", post(handlers::execute_gate_out))
        .layer(cors)
        .with_state(AppState { pool });

    let addr = format!("0.0.0.0:{}", port);
    println!("[yardgrid-api] Rust Axum listening on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

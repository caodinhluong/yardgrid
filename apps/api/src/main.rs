use sqlx::postgres::PgPoolOptions;
use std::env;
use tokio::sync::broadcast;

use yardgrid_api::{build_router, db, handlers::AppState};

#[tokio::main]
async fn main() {
    let database_url = env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://yardgrid:yardgrid_dev@localhost:5437/yardgrid".to_string());
    let port = env::var("API_PORT").unwrap_or_else(|_| "8082".to_string());
    let auto_seed = env::var("AUTO_SEED").unwrap_or_else(|_| "true".to_string()) == "true";
    let jwt_secret = env::var("JWT_SECRET")
        .unwrap_or_else(|_| "yardgrid-v2-dev-jwt-secret-change-in-prod".to_string());

    let pool = PgPoolOptions::new()
        .max_connections(20)
        .connect(&database_url)
        .await
        .expect("Failed to connect to PostgreSQL");

    db::run_migrations(&pool)
        .await
        .expect("Failed to apply YardGrid v2 migrations");

    if auto_seed {
        db::seed_demo_terminal(&pool)
            .await
            .expect("Failed to seed Hai Phong ICD demo terminal");
    }

    let (events_tx, _) = broadcast::channel(256);
    let app = build_router(AppState {
        pool,
        jwt_secret,
        events_tx,
    });

    let addr = format!("0.0.0.0:{}", port);
    println!("[yardgrid-api v2.0] Rust Axum listening on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

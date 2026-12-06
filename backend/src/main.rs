mod auth;
mod db;
mod error;
mod routes;

use sqlx::mysql::MySqlPool;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
pub struct AppState {
    pub db: MySqlPool,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=debug")),
        )
        .init();

    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "mysql://root:root@localhost:3306/erp".to_string());

    let db = db::create_pool(&database_url)?;

    // 数据库不可达时不阻塞启动：健康检查接口会如实反映状态
    if let Err(e) = sqlx::query("SELECT 1").execute(&db).await {
        tracing::warn!("MySQL 暂时不可达，服务仍会启动（/api/health 会报告数据库状态）: {e}");
    }

    let state = AppState { db: db.clone() };
    let app = routes::router(state)
        .layer(TraceLayer::new_for_http())
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        );

    let addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("ERP 后端服务启动: http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}


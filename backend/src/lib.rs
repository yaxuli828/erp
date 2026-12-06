pub mod auth;
pub mod db;
pub mod error;
pub mod routes;

use sqlx::mysql::MySqlPool;

#[derive(Clone)]
pub struct AppState {
    pub db: MySqlPool,
}

/// 组装路由（不含 CORS/trace 层），供 main 与集成测试复用
pub fn build_router(state: AppState) -> axum::Router {
    routes::router(state)
}
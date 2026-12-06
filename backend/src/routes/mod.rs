mod health;
mod items;

use crate::AppState;
use axum::Router;

/// 构建应用路由
pub fn router(state: AppState) -> Router {
    Router::new()
        .nest("/api/health", health::routes())
        .nest("/api/items", items::routes())
        .with_state(state)
}
mod auth;
mod health;
mod items;
mod users;

use crate::auth::auth_guard;
use crate::AppState;
use axum::middleware;
use axum::Router;

/// 构建应用路由
pub fn router(state: AppState) -> Router {
    Router::new()
        .nest("/api/health", health::routes())
        .nest("/api/auth", auth::routes())
        .nest("/api/items", items::routes().layer(middleware::from_fn(auth_guard)))
        .nest("/api/users", users::routes())
        .with_state(state)
}
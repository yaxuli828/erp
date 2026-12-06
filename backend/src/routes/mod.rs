mod auth;
mod health;
mod items;
mod meta;
mod products;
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
        .nest("/api/products", products::routes())
        .nest("/api/units", meta::units::routes())
        .nest("/api/categories", meta::categories::routes())
        .with_state(state)
}
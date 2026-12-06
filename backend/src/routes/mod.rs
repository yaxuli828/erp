mod auth;
mod categories;
mod health;
mod products;
mod rbac;
mod units;
mod users;

use crate::AppState;
use axum::Router;

/// 构建应用路由
pub fn router(state: AppState) -> Router {
    Router::new()
        .nest("/api/health", health::routes())
        .nest("/api/auth", auth::routes())
        .nest("/api/users", users::routes())
        .nest("/api/categories", categories::routes())
        .nest("/api/products", products::routes())
        .nest("/api/units", units::routes())
        .nest("/api", rbac::routes())
        .with_state(state)
}
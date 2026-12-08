mod auth;
mod categories;
mod health;
mod products;
mod rbac;
mod units;
mod users;

use crate::AppState;
use axum::Router;
use serde::Deserialize;

/// 判断是否为 MySQL 唯一键冲突（错误码 1062）；各模块把并发下的先查后插竞态映射为 400
pub fn is_duplicate_key(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if db.code().as_deref() == Some("1062"))
}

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

/// 列表接口分页参数上限
pub const MAX_PAGE_SIZE: i64 = 500;

/// 列表接口通用分页参数：
/// 不传 page_size 时返回全量数组（兼容旧行为）；
/// 传 page_size 时返回 { items, total, page, page_size }
/// 注：字段用 String 承载——serde_urlencoded 在 flatten 场景下只会给出字符串值
#[derive(Debug, Default, Deserialize)]
pub struct PageQuery {
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub page_size: Option<String>,
}

impl PageQuery {
    /// 归一化分页参数；未请求分页（或缺省 page_size / 非法值）时返回 None
    pub fn resolve(&self) -> Option<(i64, i64)> {
        let page_size = self.page_size.as_deref()?.trim().parse::<i64>().ok()?;
        if page_size <= 0 {
            return None;
        }
        let page_size = page_size.min(MAX_PAGE_SIZE);
        let page = self
            .page
            .as_deref()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(1)
            .max(1);
        Some((page, page_size))
    }
}
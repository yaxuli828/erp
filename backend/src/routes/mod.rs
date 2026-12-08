mod auth;
mod categories;
mod health;
mod products;
mod rbac;
mod units;
mod users;

use crate::error::{AppError, AppResult};
use crate::AppState;
use axum::Router;
use serde::Deserialize;

/// 判断是否为 MySQL 唯一键冲突（错误码 1062）；各模块把并发下的先查后插竞态映射为 400
pub fn is_duplicate_key(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if db.code().as_deref() == Some("1062"))
}

/// 判断是否为 MySQL 外键约束失败（错误码 1452）；把"引用对象被并发删除"映射为 400 而非 500
pub fn is_fk_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if db.code().as_deref() == Some("1452"))
}

/// 管理员变更互斥锁（MySQL 命名锁，连接级）：
/// 用户删除/改角色绑定 admin 时，"全局至少保留一名管理员"的检查与写入必须串行化，
/// 否则两个管理员并发互撤/对删可双双通过检查导致零管理员。
/// 用法：`let _lock = acquire_admin_lock(&state.db).await?;` 持有至离开作用域（自动释放）。
pub async fn acquire_admin_lock(db: &sqlx::mysql::MySqlPool) -> AppResult<sqlx::pool::PoolConnection<sqlx::mysql::MySql>> {
    let mut conn = db.acquire().await?;
    let locked: (Option<i8>,) = sqlx::query_as("SELECT GET_LOCK('erp_admin_change', 5)")
        .fetch_one(&mut *conn)
        .await?;
    if locked.0 != Some(1) {
        return Err(AppError::Internal("系统繁忙，请稍后重试".into()));
    }
    Ok(conn)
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
    /// 归一化分页参数；未请求分页（不传 page_size）时返回 None（兼容旧行为返回全量）。
    /// page_size 非法（无法解析 / 非正数）时返回 400，不再静默退化为全表查询；
    /// page 做溢出钳制，保证 (page - 1) * page_size 不超出 i64。
    pub fn resolve(&self) -> AppResult<Option<(i64, i64)>> {
        let Some(raw) = self.page_size.as_deref() else {
            return Ok(None);
        };
        let page_size = raw
            .trim()
            .parse::<i64>()
            .map_err(|_| AppError::BadRequest("page_size 必须为正整数".into()))?;
        if page_size <= 0 {
            return Err(AppError::BadRequest("page_size 必须为正整数".into()));
        }
        let page_size = page_size.min(MAX_PAGE_SIZE);
        let page = self
            .page
            .as_deref()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(1)
            .max(1);
        // 防溢出：page 钳制到 (page-1)*page_size <= i64::MAX
        let max_page = i64::MAX / page_size;
        let page = page.min(max_page.saturating_add(1));
        Ok(Some((page, page_size)))
    }
}
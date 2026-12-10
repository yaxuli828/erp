mod auth;
mod batch_templates;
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

/// 从 sqlx::Error 中取出 MySQL 错误号（1062/1452/1213/1205 等）。
/// 注意：DatabaseError::code() 返回的是 SQLSTATE（如唯一键冲突为 23000），不是错误号；
/// 必须 downcast 到 MySqlDatabaseError 用 number() 比对（批次属性模版冒烟测试实测发现）。
fn mysql_number(e: &sqlx::Error) -> Option<u16> {
    match e {
        sqlx::Error::Database(db) => db
            .as_error()
            .downcast_ref::<sqlx::mysql::MySqlDatabaseError>()
            .map(|m| m.number()),
        _ => None,
    }
}

/// 判断是否为 MySQL 唯一键冲突（错误号 1062）；各模块把并发下的先查后插竞态映射为 400
pub fn is_duplicate_key(e: &sqlx::Error) -> bool {
    mysql_number(e) == Some(1062)
}

/// 判断是否为 MySQL 外键约束失败（错误号 1452）；把"引用对象被并发删除"映射为 400 而非 500
pub fn is_fk_violation(e: &sqlx::Error) -> bool {
    mysql_number(e) == Some(1452)
}

/// 判断是否为 MySQL 死锁（1213）或锁等待超时（1205）：
/// InnoDB 已自动回滚受害事务，数据无损；映射为"可重试"提示而非笼统的数据库 500
pub fn is_deadlock(e: &sqlx::Error) -> bool {
    matches!(mysql_number(e), Some(1213) | Some(1205))
}

/// LIKE 通配符转义：把用户搜索词中的 `\` `%` `_` 转义为字面量。
/// 用法：SQL 写 `LIKE ? ESCAPE '\\'`，绑定值传 `format!("%{}%", escape_like(q))`。
/// 注意：ESCAPE 子句里的 '\\' 在 MySQL 字符串字面量中表示单个反斜杠转义符。
pub fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// 管理员变更互斥锁的锁名
pub const ADMIN_LOCK_KEY: &str = "erp_admin_change";

/// 管理员变更互斥锁（MySQL 命名锁，会话级）：
/// 用户删除/改角色绑定 admin 时，"全局至少保留一名管理员"的检查与写入必须串行化，
/// 否则两个管理员并发互撤/对删可双双通过检查导致零管理员。
///
/// 重要：命名锁归属于数据库会话而不是 Rust 对象——连接归还连接池时锁不会释放，
/// sqlx 归还连接也不执行任何钩子。因此必须在临界区结束前显式调用 `release()`，
/// 绝不能依赖作用域结束 drop"自动释放"（那会把持锁会话带回池中造成锁泄漏）。
///
/// 推荐用法：取锁后把临界区逻辑放进内层 async 块，块返回后无条件 release 再回传结果：
/// ```ignore
/// let lock = AdminLock::acquire(&state.db).await?;
/// let res: AppResult<T> = async { /* 临界区，可自由使用 ? 提前返回 */ }.await;
/// lock.release().await;
/// res
/// ```
pub struct AdminLock {
    conn: sqlx::pool::PoolConnection<sqlx::mysql::MySql>,
}

impl AdminLock {
    /// 取管理员变更锁（最多等待 5 秒，超时返回 500"系统繁忙"）
    pub async fn acquire(db: &sqlx::mysql::MySqlPool) -> AppResult<Self> {
        let mut conn = db.acquire().await?;
        let locked: (Option<i8>,) = sqlx::query_as(&format!("SELECT GET_LOCK('{ADMIN_LOCK_KEY}', 5)"))
            .fetch_one(&mut *conn)
            .await?;
        if locked.0 != Some(1) {
            return Err(AppError::Internal("系统繁忙，请稍后重试".into()));
        }
        Ok(Self { conn })
    }

    /// 显式释放（必须在 acquire 的同一连接上执行）。
    /// 释放失败仅告警：该连接会被池回收（idle_timeout），锁随会话销毁，不会永久泄漏。
    pub async fn release(&mut self) {
        let res: Result<(Option<i8>,), sqlx::Error> =
            sqlx::query_as(&format!("SELECT RELEASE_LOCK('{ADMIN_LOCK_KEY}')"))
                .fetch_one(&mut *self.conn)
                .await;
        if !matches!(res, Ok((Some(1),))) {
            tracing::warn!("管理员锁释放异常（连接将归还池，锁随会话最终回收）: {res:?}");
        }
    }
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
        .nest("/api/batch-templates", batch_templates::routes())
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
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::{hash_password, AuthUser};
use crate::error::{AppError, AppResult};
use crate::routes::rbac::{has_perm, require_perm};
use crate::AppState;

/// 字段长度上限（与迁移中 VARCHAR 定义一致）：超长直接 400，避免 MySQL 1406 变 500
const USERNAME_MAX: usize = 64;
const DISPLAY_NAME_MAX: usize = 64;
const PASSWORD_MAX: usize = 72; // bcrypt 超过 72 字节会被静默截断，明确拒绝

/// 密码长度校验：按原始串（不 trim）字符数判 6–72。
/// 校验与哈希必须同口径——若校验 trim 而哈希原始串，"ab    " 类密码会出现
/// "校验看似通过/拒绝但登录行为不一致"的歧义；统一按原始串计字符。
fn check_password_len(pw: &str) -> AppResult<()> {
    if pw.chars().count() < 6 || pw.chars().count() > PASSWORD_MAX {
        return Err(AppError::BadRequest("密码长度须在 6–72 位之间".into()));
    }
    Ok(())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        // import 整包提交可达数万行：显式抬高请求体上限至 10MB（axum 默认 2MB 会 413，
        // Node 端 readBody 无限制——抬高 Rust 恢复双端一致；其余路由仍用默认上限）
        .route(
            "/import",
            post(import).layer(axum::extract::DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route("/{id}", axum::routing::put(update).delete(remove))
}

#[derive(Debug, Serialize)]
pub struct UserOut {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub roles: Vec<String>,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateUser {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub role_ids: Vec<i64>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUser {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub role_ids: Option<Vec<i64>>,
}

/// 查询用户的角色编码列表
async fn user_role_codes(state: &AppState, user_id: i64) -> AppResult<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// 写入审计日志；失败只告警，不影响主流程
async fn audit(state: &AppState, actor: &str, action: &str, target: &str, detail: &str) {
    if let Err(e) = sqlx::query(
        "INSERT INTO audit_logs (actor, action, target, detail) VALUES (?, ?, ?, ?)",
    )
    .bind(actor)
    .bind(action)
    .bind(target)
    .bind(detail)
    .execute(&state.db)
    .await
    {
        tracing::warn!("审计日志写入失败: {e}");
    }
}


/// POST /api/users/import —— Excel 导入用户
#[derive(Debug, Deserialize)]
pub struct UserImportItem {
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UserImportPayload {
    pub items: Vec<UserImportItem>,
}

#[derive(Debug, Serialize)]
pub struct UserFailedRow {
    pub row: usize,
    pub cols: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct UserImportResult {
    pub total: usize,
    pub created: usize,
    pub failed: Vec<UserFailedRow>,
}

async fn import(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<UserImportPayload>,
) -> AppResult<Json<UserImportResult>> {
    crate::routes::rbac::require_perm(&auth, &state.db, "btn:permission:import").await?;

    let existing: Vec<(String,)> = sqlx::query_as("SELECT username FROM users")
        .fetch_all(&state.db)
        .await?;
    // users.username 为 ci 排序规则（大小写不敏感），去重须按小写归一，
    // 否则 "Alice"/"alice" 双双通过检查后撞唯一键导致整单回滚
    let mut seen: std::collections::HashSet<String> =
        existing.into_iter().map(|r| r.0.to_lowercase()).collect();

    let mut result = UserImportResult {
        total: p.items.len(),
        created: 0,
        failed: vec![],
    };

    // 导入可能分配 admin 角色：取全局管理员锁，与删除/改角色串行化。
    // 大小写不敏感判定：角色查找走 ci 排序规则，"ADMIN"/"Admin" 同样绑定 admin 角色，
    // 须同样取锁（否则并发删除管理员时此导入绕过串行化防护）
    let has_admin_row = p
        .items
        .iter()
        .any(|it| it.role.as_deref().map(str::trim).is_some_and(|r| r.eq_ignore_ascii_case("admin")));
    let mut admin_lock = if has_admin_row {
        Some(crate::routes::AdminLock::acquire(&state.db).await?)
    } else {
        None
    };

    // 整体事务：任一行 SQL 出错则全部回滚，避免半截导入。
    // 临界区包在内层 async 块中：所有提前返回路径都会走出块，随后无条件释放管理员锁
    // （MySQL 命名锁不随连接归还池而消失，禁止依赖 drop"自动释放"）。
    let tx_result: AppResult<()> = async {
        let mut tx = state.db.begin().await?;
        for (i, item) in p.items.iter().enumerate() {
            let username = item.username.trim().to_string();
            let display = item.display_name.as_deref().unwrap_or("").trim().to_string();
            let role_code = item.role.as_deref().map(str::trim).unwrap_or("").to_string();
            let cols = vec![username.clone(), String::new(), display.clone(), role_code.clone()];
            if username.is_empty() {
                result.failed.push(UserFailedRow { row: i + 1, cols, reason: "用户名（必填）未填写".into() });
                continue;
            }
            if username.chars().count() > USERNAME_MAX {
                result.failed.push(UserFailedRow { row: i + 1, cols, reason: format!("用户名最长 {USERNAME_MAX} 位") });
                continue;
            }
            if display.chars().count() > DISPLAY_NAME_MAX {
                result.failed.push(UserFailedRow { row: i + 1, cols, reason: format!("显示名最长 {DISPLAY_NAME_MAX} 位") });
                continue;
            }
            if item.password.trim().len() < 6 || item.password.len() > PASSWORD_MAX {
                result.failed.push(UserFailedRow { row: i + 1, cols, reason: "密码长度须在 6–72 位之间".into() });
                continue;
            }
            if !seen.insert(username.to_lowercase()) {
                result.failed.push(UserFailedRow { row: i + 1, cols, reason: "用户名已存在".into() });
                continue;
            }
            let mut role_id: Option<i64> = None;
            let mut legacy_role = "operator";
            if !role_code.is_empty() {
                // 一并取库中真实 code：ci 匹配下输入可能大小写不一（"ADMIN"），
                // legacy role 列须按库中权威 code 判定（与 create/update 同口径）
                let row: Option<(i64, String)> = sqlx::query_as("SELECT id, code FROM roles WHERE code = ?")
                    .bind(&role_code)
                    .fetch_optional(&mut *tx)
                    .await?;
                match row {
                    Some((rid, actual_code)) => {
                        role_id = Some(rid);
                        // 与 create 一致：分配 admin 角色时 legacy role 列同步为 admin
                        if actual_code.eq_ignore_ascii_case("admin") {
                            legacy_role = "admin";
                        }
                    }
                    None => {
                        seen.remove(&username.to_lowercase());
                        result.failed.push(UserFailedRow { row: i + 1, cols, reason: format!("角色「{role_code}」不存在") });
                        continue;
                    }
                }
            }
            let hash = hash_password(&item.password)?;
            let ins = sqlx::query(
                "INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(&username)
            .bind(hash)
            .bind(&display)
            .bind(legacy_role)
            .bind(&auth.username)
            .bind(&auth.username)
            .execute(&mut *tx)
            .await;
            // 并发导入撞唯一键/角色被并发删除：按行失败而非整单回滚
            let new_id = match ins {
                Ok(r) => r.last_insert_id() as i64,
                Err(e) => {
                    seen.remove(&username.to_lowercase());
                    if crate::routes::is_duplicate_key(&e) {
                        result.failed.push(UserFailedRow { row: i + 1, cols, reason: "用户名已存在".into() });
                        continue;
                    }
                    if crate::routes::is_fk_violation(&e) {
                        result.failed.push(UserFailedRow { row: i + 1, cols, reason: format!("角色「{role_code}」不存在") });
                        continue;
                    }
                    // 并发导入行序交错撞唯一索引 gap lock 可死锁：InnoDB 已回滚本单，
                    // 映射为可重试提示（与 categories import 一致）
                    if crate::routes::is_deadlock(&e) {
                        return Err(AppError::Internal(
                            "系统繁忙，请稍后重试（并发导入冲突，本次导入已回滚）".into(),
                        ));
                    }
                    return Err(e.into());
                }
            };
            if let Some(rid) = role_id {
                let res = sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
                    .bind(new_id)
                    .bind(rid)
                    .execute(&mut *tx)
                    .await;
                if let Err(e) = res {
                    // 用户行已插入，角色绑定失败须撤掉该用户，避免悬空
                    sqlx::query("DELETE FROM users WHERE id = ?")
                        .bind(new_id)
                        .execute(&mut *tx)
                        .await?;
                    // 该用户行已撤销，释放文件内去重占位（与上方插入失败路径一致），
                    // 否则同文件后续同名行被误报"用户名已存在"（实际该行已回滚删除）
                    seen.remove(&username.to_lowercase());
                    if crate::routes::is_duplicate_key(&e) {
                        result.failed.push(UserFailedRow { row: i + 1, cols, reason: "角色重复分配".into() });
                        continue;
                    }
                    if crate::routes::is_fk_violation(&e) {
                        result.failed.push(UserFailedRow { row: i + 1, cols, reason: format!("角色「{role_code}」不存在") });
                        continue;
                    }
                    // 死锁/锁等待超时：InnoDB 已回滚本单，映射为可重试提示
                    if crate::routes::is_deadlock(&e) {
                        return Err(AppError::Internal(
                            "系统繁忙，请稍后重试（并发导入冲突，本次导入已回滚）".into(),
                        ));
                    }
                    return Err(e.into());
                }
            }
            result.created += 1;
        }
        // 死锁也可能在 commit 时才被 InnoDB 检出，同样映射为可重试提示
        if let Err(e) = tx.commit().await {
            if crate::routes::is_deadlock(&e) {
                return Err(AppError::Internal(
                    "系统繁忙，请稍后重试（并发导入冲突，本次导入已回滚）".into(),
                ));
            }
            return Err(e.into());
        }
        Ok(())
    }
    .await;
    if let Some(lock) = admin_lock.as_mut() {
        lock.release().await;
    }
    tx_result?;
    audit(
        &state,
        &auth.username,
        "user.import",
        "",
        &format!("共 {} 行，成功 {} 行，失败 {} 行", result.total, result.created, result.failed.len()),
    )
    .await;

    Ok(Json(result))
}

async fn to_out(state: &AppState, id: i64) -> AppResult<UserOut> {
    let row: (i64, String, String, String, String, String, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT id, username, display_name, role, created_by, updated_by,
                    DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                    DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
             FROM users WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("用户 {id} 不存在")))?;
    Ok(UserOut {
        id: row.0,
        username: row.1,
        display_name: row.2,
        role: row.3,
        created_by: row.4,
        updated_by: row.5,
        created_at: row.6,
        updated_at: row.7,
        roles: user_role_codes(state, id).await?,
    })
}

const USER_SELECT: &str = "SELECT id, username, display_name, role, created_by, updated_by,
        DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
        DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
    FROM users";

/// GET /api/users —— 用户列表（需权限管理菜单权限；page/page_size 可选分页）
async fn list(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(f): Query<crate::routes::PageQuery>,
) -> AppResult<Json<Value>> {
    require_perm(&auth, &state.db, "menu:permission:users").await?;
    let paging = f.resolve()?;
    let rows: Vec<(i64, String, String, String, String, String, Option<String>, Option<String>)> =
        if let Some((page, page_size)) = paging {
            sqlx::query_as(&format!("{USER_SELECT} ORDER BY id LIMIT ? OFFSET ?"))
                .bind(page_size)
                .bind((page - 1) * page_size)
                .fetch_all(&state.db)
                .await?
        } else {
            sqlx::query_as(&format!("{USER_SELECT} ORDER BY id"))
                .fetch_all(&state.db)
                .await?
        };
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        out.push(UserOut {
            id: r.0,
            username: r.1,
            display_name: r.2,
            role: r.3,
            created_by: r.4,
            updated_by: r.5,
            created_at: r.6,
            updated_at: r.7,
            roles: user_role_codes(&state, r.0).await?,
        });
    }
    // 分页请求需带 total
    if let Some((page, page_size)) = paging {
        let (total,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
            .fetch_one(&state.db)
            .await?;
        return Ok(Json(json!({ "items": out, "total": total, "page": page, "page_size": page_size })));
    }
    Ok(Json(json!(out)))
}

/// POST /api/users —— 创建用户并分配角色
async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateUser>,
) -> AppResult<Json<UserOut>> {
    require_perm(&auth, &state.db, "btn:permission:create").await?;
    let username = payload.username.trim().to_string();
    if username.is_empty() {
        return Err(AppError::BadRequest("用户名不能为空".into()));
    }
    if username.chars().count() > USERNAME_MAX {
        return Err(AppError::BadRequest(format!("用户名最长 {USERNAME_MAX} 位")));
    }
    check_password_len(&payload.password)?;
    let display = payload.display_name.as_deref().unwrap_or("").trim().to_string();
    if display.chars().count() > DISPLAY_NAME_MAX {
        return Err(AppError::BadRequest(format!("显示名最长 {DISPLAY_NAME_MAX} 位")));
    }

    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE username = ?")
        .bind(&username)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!("用户名 {username} 已存在")));
    }

    // 角色去重（重复 id 会撞 user_roles 唯一键）并校验存在
    let mut role_ids: Vec<i64> = Vec::new();
    let mut role_codes: Vec<String> = Vec::new();
    for rid in &payload.role_ids {
        if role_ids.contains(rid) {
            continue;
        }
        let row: Option<(String,)> = sqlx::query_as("SELECT code FROM roles WHERE id = ?")
            .bind(rid)
            .fetch_optional(&state.db)
            .await?;
        match row {
            Some(r) => {
                role_ids.push(*rid);
                role_codes.push(r.0);
            }
            None => return Err(AppError::BadRequest(format!("角色 {rid} 不存在"))),
        }
    }
    let legacy_role = if role_codes.iter().any(|c| c.eq_ignore_ascii_case("admin")) {
        "admin"
    } else {
        "operator"
    };

    let hash = hash_password(&payload.password)?;
    // 与删除/改角色串行化，防止并发制造管理员数量竞态。
    // 临界区包在内层 async 块中，块结束后无条件显式释放管理员锁
    // （命名锁不随连接归还池而消失，禁止依赖 drop"自动释放"）。
    let mut admin_lock = crate::routes::AdminLock::acquire(&state.db).await?;
    let created: AppResult<i64> = async {
        let mut tx = state.db.begin().await?;
        let res = sqlx::query(
            "INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&username)
        .bind(hash)
        .bind(&display)
        .bind(legacy_role)
        .bind(&auth.username)
        .bind(&auth.username)
        .execute(&mut *tx)
        .await;
        // 并发下 username 唯一键冲突兜底为 400（先查后插的竞态窗口）
        let id = match res {
            Ok(r) => r.last_insert_id() as i64,
            Err(e) if crate::routes::is_duplicate_key(&e) => {
                return Err(AppError::BadRequest(format!("用户名 {username} 已存在")))
            }
            Err(e) => return Err(e.into()),
        };
        for rid in &role_ids {
            let res = sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
                .bind(id)
                .bind(rid)
                .execute(&mut *tx)
                .await;
            // 角色在校验后被并发删除：映射为 400 而非 FK 500
            if let Err(e) = res {
                if crate::routes::is_duplicate_key(&e) {
                    return Err(AppError::BadRequest("角色重复分配".into()));
                }
                if crate::routes::is_fk_violation(&e) {
                    return Err(AppError::BadRequest(format!("角色 {rid} 不存在")));
                }
                return Err(e.into());
            }
        }
        tx.commit().await?;
        Ok(id)
    }
    .await;
    admin_lock.release().await;
    let id = created?;

    Ok(Json(to_out(&state, id).await?))
}

/// PUT /api/users/{id} —— 修改显示名/密码/角色分配
async fn update(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateUser>,
) -> AppResult<Json<UserOut>> {
    require_perm(&auth, &state.db, "btn:permission:update").await?;

    let target: Option<(String,)> = sqlx::query_as("SELECT username FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let target = match target {
        Some((name,)) => name,
        None => return Err(AppError::NotFound(format!("用户 {id} 不存在"))),
    };

    // 先做全部输入校验，再进入事务，避免中途失败留下半截修改
    if let Some(password) = payload.password.as_deref() {
        check_password_len(password)?;
    }
    // 显示名先 trim 再校验并绑定：校验用 trim 值而绑定原始值会让
    // "abc…(含空白凑满64)" 等输入绕过落库口径（与同文件 import 一致）
    let display_trimmed = payload
        .display_name
        .as_deref()
        .map(|s| s.trim().to_string());
    if let Some(name) = display_trimmed.as_deref() {
        if name.chars().count() > DISPLAY_NAME_MAX {
            return Err(AppError::BadRequest(format!("显示名最长 {DISPLAY_NAME_MAX} 位")));
        }
    }
    // 角色分配变更：去重 + 校验存在性（避免 FK 错误变 500），并记录角色编码供防零管理员判断
    let mut role_ids: Vec<i64> = Vec::new();
    let mut role_codes: Vec<String> = Vec::new();
    if let Some(raw) = payload.role_ids.as_ref() {
        for rid in raw {
            if role_ids.contains(rid) {
                continue;
            }
            let row: Option<(String,)> = sqlx::query_as("SELECT code FROM roles WHERE id = ?")
                .bind(rid)
                .fetch_optional(&state.db)
                .await?;
            match row {
                Some(r) => {
                    role_ids.push(*rid);
                    role_codes.push(r.0);
                }
                None => return Err(AppError::BadRequest(format!("角色 {rid} 不存在"))),
            }
        }
    }
    let changing_roles = payload.role_ids.is_some();

    // 角色绑定变更时先取全局管理员锁（先于事务获取避免死锁），
    // 使"防零管理员"检查与写入串行化；临界区结束后无条件显式释放
    let mut admin_lock = if changing_roles {
        Some(crate::routes::AdminLock::acquire(&state.db).await?)
    } else {
        None
    };

    // 角色 / 显示名 / 密码 / updated_by 在同一事务内提交
    let out: AppResult<Json<UserOut>> = async {
        let mut tx = state.db.begin().await?;
        if changing_roles {
            // 防零管理员：当前绑 admin 且新角色集无 admin 时，系统必须仍有其他管理员
            let had_admin: Option<(i64,)> = sqlx::query_as(
                "SELECT ur.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                 WHERE ur.user_id = ? AND r.code = 'admin'",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            if had_admin.is_some() && !role_codes.iter().any(|c| c.eq_ignore_ascii_case("admin")) {
                if id == auth.id {
                    return Err(AppError::BadRequest("不能取消自己的管理员角色".into()));
                }
                let others: Option<(i64,)> = sqlx::query_as(
                    "SELECT ur.user_id FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                     WHERE r.code = 'admin' AND ur.user_id <> ?",
                )
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
                if others.is_none() {
                    return Err(AppError::BadRequest("系统必须至少保留一名管理员".into()));
                }
            }
            sqlx::query("DELETE FROM user_roles WHERE user_id = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            for rid in &role_ids {
                let res = sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
                    .bind(id)
                    .bind(rid)
                    .execute(&mut *tx)
                    .await;
                // 角色在校验后被并发删除：映射为 400 而非 FK 500
                if let Err(e) = res {
                    if crate::routes::is_duplicate_key(&e) {
                        return Err(AppError::BadRequest("角色重复分配".into()));
                    }
                    if crate::routes::is_fk_violation(&e) {
                        return Err(AppError::BadRequest(format!("角色 {rid} 不存在")));
                    }
                    return Err(e.into());
                }
            }
            // 同步 legacy role 列（在同一事务连接上查，读到的是本次修改后的角色）
            let has_admin = role_codes.iter().any(|c| c.eq_ignore_ascii_case("admin"));
            sqlx::query("UPDATE users SET role = ? WHERE id = ?")
                .bind(if has_admin { "admin" } else { "operator" })
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        if let Some(name) = display_trimmed.as_deref() {
            sqlx::query("UPDATE users SET display_name = ? WHERE id = ?")
                .bind(name)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        if let Some(password) = payload.password.as_deref() {
            let hash = hash_password(password)?;
            // token_version +1：该用户此前签发的所有 JWT 立即失效，需重新登录
            sqlx::query("UPDATE users SET password_hash = ?, token_version = token_version + 1 WHERE id = ?")
                .bind(hash)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("UPDATE users SET updated_by = ? WHERE id = ?")
            .bind(&auth.username)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        if payload.password.is_some() {
            audit(&state, &auth.username, "user.password", &target, "修改了用户密码，旧登录态已失效").await;
        }

        Ok(Json(to_out(&state, id).await?))
    }
    .await;

    if let Some(lock) = admin_lock.as_mut() {
        lock.release().await;
    }
    out
}

/// DELETE /api/users/{id} —— 删除用户（不能删自己；不能删掉最后一名管理员）
async fn remove(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    require_perm(&auth, &state.db, "btn:permission:delete").await?;
    if id == auth.id {
        return Err(AppError::BadRequest("不能删除自己".into()));
    }
    // 删除前先取用户名，供审计日志使用（删除后查不到）
    let name: Option<(String,)> = sqlx::query_as("SELECT username FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    // 无条件取全局管理员锁：删除可能移除一名管理员，"是否管理员"的判定与
    // "剩余管理员数"检查都必须在锁内完成，否则锁外读取的过期判定会绕过防护
    // （并发授予 admin 后再删除可致零管理员）。删除是低频操作，无条件加锁代价可接受。
    let mut admin_lock = crate::routes::AdminLock::acquire(&state.db).await?;
    let res: AppResult<()> = async {
        let is_admin_user: Option<(i64,)> = sqlx::query_as(
            "SELECT ur.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id
             WHERE ur.user_id = ? AND r.code = 'admin'",
        )
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
        let mut tx = state.db.begin().await?;
        if is_admin_user.is_some() {
            // 防零管理员：删掉该用户后，系统必须仍有其他绑 admin 角色的用户
            let others: Option<(i64,)> = sqlx::query_as(
                "SELECT ur.user_id FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                 WHERE r.code = 'admin' AND ur.user_id <> ?",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            if others.is_none() {
                return Err(AppError::BadRequest("系统必须至少保留一名管理员".into()));
            }
        }
        sqlx::query("DELETE FROM user_roles WHERE user_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let result = sqlx::query("DELETE FROM users WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if result.rows_affected() == 0 {
            return Err(AppError::NotFound(format!("用户 {id} 不存在")));
        }
        tx.commit().await?;
        Ok(())
    }
    .await;
    admin_lock.release().await;
    res?;
    audit(
        &state,
        &auth.username,
        "user.delete",
        &name.map(|(n,)| n).unwrap_or_default(),
        &format!("删除了用户 #{id}"),
    )
    .await;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// 供其他模块复用：判断权限（保留导出）
#[allow(dead_code)]
pub async fn user_has_perm(db: &sqlx::mysql::MySqlPool, user_id: i64, code: &str) -> AppResult<bool> {
    has_perm(db, user_id, code).await
}
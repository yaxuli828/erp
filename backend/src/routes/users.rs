use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::{hash_password, AuthUser};
use crate::error::{AppError, AppResult};
use crate::routes::rbac::{has_perm, require_perm};
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/import", post(import))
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
    let mut seen: std::collections::HashSet<String> =
        existing.into_iter().map(|r| r.0).collect();

    let mut result = UserImportResult {
        total: p.items.len(),
        created: 0,
        failed: vec![],
    };

    // 整体事务：任一行 SQL 出错则全部回滚，避免半截导入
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
        if item.password.trim().len() < 6 {
            result.failed.push(UserFailedRow { row: i + 1, cols, reason: "密码至少 6 位".into() });
            continue;
        }
        if !seen.insert(username.clone()) {
            result.failed.push(UserFailedRow { row: i + 1, cols, reason: "用户名已存在".into() });
            continue;
        }
        let mut role_id: Option<i64> = None;
        let legacy_role = "operator";
        if !role_code.is_empty() {
            let row: Option<(i64,)> = sqlx::query_as("SELECT id FROM roles WHERE code = ?")
                .bind(&role_code)
                .fetch_optional(&mut *tx)
                .await?;
            match row {
                Some((rid,)) => {
                    role_id = Some(rid);
                }
                None => {
                    seen.remove(&username);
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
        .await?;
        let new_id = ins.last_insert_id() as i64;
        if let Some(rid) = role_id {
            sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
                .bind(new_id)
                .bind(rid)
                .execute(&mut *tx)
                .await?;
        }
        result.created += 1;
    }
    tx.commit().await?;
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
    if username.is_empty() || payload.password.len() < 6 {
        return Err(AppError::BadRequest("用户名不能为空，密码至少 6 位".into()));
    }

    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE username = ?")
        .bind(&username)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!("用户名 {username} 已存在")));
    }

    // 校验角色存在
    let mut role_codes: Vec<String> = Vec::new();
    for rid in &payload.role_ids {
        let row: Option<(String,)> = sqlx::query_as("SELECT code FROM roles WHERE id = ?")
            .bind(rid)
            .fetch_optional(&state.db)
            .await?;
        match row {
            Some(r) => role_codes.push(r.0),
            None => return Err(AppError::BadRequest(format!("角色 {rid} 不存在"))),
        }
    }
    let legacy_role = if role_codes.iter().any(|c| c == "admin") {
        "admin"
    } else {
        "operator"
    };

    let hash = hash_password(&payload.password)?;
    let id = {
        let mut tx = state.db.begin().await?;
        let res = sqlx::query(
            "INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&username)
        .bind(hash)
        .bind(payload.display_name.as_deref().unwrap_or(""))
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
        for rid in &payload.role_ids {
            sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
                .bind(id)
                .bind(rid)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        id
    };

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
        if password.len() < 6 {
            return Err(AppError::BadRequest("密码至少 6 位".into()));
        }
    }
    // 角色分配变更：校验角色存在性（避免 FK 错误变 500），并防止移除最后一个管理员
    if let Some(role_ids) = payload.role_ids.as_ref() {
        let mut new_codes: Vec<String> = Vec::new();
        for rid in role_ids {
            let row: Option<(String,)> = sqlx::query_as("SELECT code FROM roles WHERE id = ?")
                .bind(rid)
                .fetch_optional(&state.db)
                .await?;
            match row {
                Some(r) => new_codes.push(r.0),
                None => return Err(AppError::BadRequest(format!("角色 {rid} 不存在"))),
            }
        }
        let had_admin: Option<(i64,)> = sqlx::query_as(
            "SELECT ur.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id
             WHERE ur.user_id = ? AND r.code = 'admin'",
        )
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
        if had_admin.is_some() && !new_codes.iter().any(|c| c == "admin") {
            if id == auth.id {
                return Err(AppError::BadRequest("不能取消自己的管理员角色".into()));
            }
            // 全局防零管理员：系统里必须至少保留一名绑定了 admin 角色的用户
            let others: Option<(i64,)> = sqlx::query_as(
                "SELECT ur.user_id FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                 WHERE r.code = 'admin' AND ur.user_id <> ?",
            )
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
            if others.is_none() {
                return Err(AppError::BadRequest("系统必须至少保留一名管理员".into()));
            }
        }
    }

    // 角色 / 显示名 / 密码 / updated_by 在同一事务内提交
    let mut tx = state.db.begin().await?;
    if let Some(role_ids) = payload.role_ids.as_ref() {
        sqlx::query("DELETE FROM user_roles WHERE user_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for rid in role_ids {
            sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
                .bind(id)
                .bind(rid)
                .execute(&mut *tx)
                .await?;
        }
        // 同步 legacy role 列（必须在同一事务连接上查，否则读到的是未提交前的旧角色）
        let has_admin = {
            let row: Option<(i64,)> = sqlx::query_as(
                "SELECT ur.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                 WHERE ur.user_id = ? AND r.code = 'admin'",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            row.is_some()
        };
        sqlx::query("UPDATE users SET role = ? WHERE id = ?")
            .bind(if has_admin { "admin" } else { "operator" })
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(name) = payload.display_name.as_deref() {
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

/// DELETE /api/users/{id} —— 删除用户（不能删自己）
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
    let mut tx = state.db.begin().await?;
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
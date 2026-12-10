use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::mysql::MySqlPool;

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/permissions", get(permissions))
        .route("/roles", get(roles).post(create_role))
        .route("/roles/{id}", axum::routing::put(update_role).delete(delete_role))
        .route("/roles/{id}/permissions", get(role_perms).put(set_role_perms))
}

// ---------- 权限判定辅助 ----------

/// 加载用户的 (是否超管, 权限编码集合)
pub async fn load_user_perms(db: &MySqlPool, user_id: i64) -> AppResult<(bool, Vec<String>)> {
    let admin: Option<(i64,)> = sqlx::query_as(
        "SELECT r.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id
         WHERE ur.user_id = ? AND r.code = 'admin'",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    let is_admin = admin.is_some();

    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT p.code, rp.state FROM user_roles ur
         JOIN role_permissions rp ON rp.role_id = ur.role_id
         JOIN permissions p ON p.id = rp.permission_id
         WHERE ur.user_id = ?",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    // 合并规则：任一角色 deny → 无权；否则任一角色 allow → 有权
    let mut denied: std::collections::HashSet<String> = Default::default();
    let mut allowed: std::collections::HashSet<String> = Default::default();
    for (code, state) in rows {
        if state == "deny" {
            denied.insert(code);
        } else {
            allowed.insert(code);
        }
    }
    allowed.retain(|c| !denied.contains(c));
    Ok((is_admin, allowed.into_iter().collect()))
}

/// 用户是否拥有某权限（admin 角色拥有全部）
pub async fn has_perm(db: &MySqlPool, user_id: i64, code: &str) -> AppResult<bool> {
    let (is_admin, perms) = load_user_perms(db, user_id).await?;
    Ok(is_admin || perms.iter().any(|c| c == code))
}

/// 登录态校验：token 中的 tv 必须与库中 users.token_version 一致，
/// 否则说明该用户在签token之后改过密码/被删除，令牌视为已撤销
pub async fn check_token_version(db: &MySqlPool, auth: &AuthUser) -> AppResult<()> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT token_version FROM users WHERE id = ?")
        .bind(auth.id)
        .fetch_optional(db)
        .await?;
    match row {
        None => Err(AppError::Unauthorized("用户不存在或已被删除".into())),
        Some((v,)) if v != auth.tv => Err(AppError::Unauthorized("登录状态已失效，请重新登录".into())),
        Some(_) => Ok(()),
    }
}

/// 接口级权限校验：先校验登录态（token_version），再校验权限，无权限返回 403
pub async fn require_perm(auth: &AuthUser, db: &MySqlPool, code: &str) -> AppResult<()> {
    check_token_version(db, auth).await?;
    if has_perm(db, auth.id, code).await? {
        Ok(())
    } else {
        Err(AppError::Forbidden(format!("缺少权限：{code}")))
    }
}

/// 接口级权限校验，同时返回 (是否超管, 权限集合) 供下游数据范围复用，避免二次查库
pub async fn require_perm_with(
    auth: &AuthUser,
    db: &MySqlPool,
    code: &str,
) -> AppResult<(bool, Vec<String>)> {
    check_token_version(db, auth).await?;
    let (is_admin, perms) = load_user_perms(db, auth.id).await?;
    if is_admin || perms.iter().any(|c| c == code) {
        Ok((is_admin, perms))
    } else {
        Err(AppError::Forbidden(format!("缺少权限：{code}")))
    }
}

/// 由 (是否超管, 权限集合) 派生单位数据范围：all / own / none
pub fn units_scope_from(is_admin: bool, perms: &[String]) -> String {
    if is_admin || perms.iter().any(|c| c == "data:units:all") {
        return "all".into();
    }
    if perms.iter().any(|c| c == "data:units:own") {
        return "own".into();
    }
    "none".to_string()
}

// ---------- 接口 ----------

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct PermRow {
    pub id: i64,
    pub code: String,
    pub r#type: String,
    pub name: String,
    pub parent_code: Option<String>,
    pub sort_order: i32,
}

/// GET /api/permissions —— 权限目录
async fn permissions(
    auth: AuthUser,
    State(state): State<AppState>,
) -> AppResult<Json<Vec<PermRow>>> {
    require_perm(&auth, &state.db, "menu:permission:roles").await?;
    let rows = sqlx::query_as::<_, PermRow>(
        "SELECT id, code, type, name, parent_code, sort_order FROM permissions ORDER BY sort_order, id",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct RoleRow {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub remark: String,
    pub is_system: bool,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RoleInput {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub remark: Option<String>,
}

/// GET /api/roles —— 角色列表
async fn roles(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Vec<RoleRow>>> {
    require_perm(&auth, &state.db, "menu:permission:roles").await?;
    let rows = sqlx::query_as::<_, RoleRow>(
        "SELECT id, code, name, remark, is_system, created_by, updated_by,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM roles ORDER BY id",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

/// POST /api/roles —— 创建角色
async fn create_role(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<RoleInput>,
) -> AppResult<Json<RoleRow>> {
    require_perm(&auth, &state.db, "btn:permission:create").await?;
    let code = p.code.trim().to_string();
    let name = p.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(AppError::BadRequest("编码和名称不能为空".into()));
    }
    // 表结构 roles.code/name VARCHAR(64)、remark VARCHAR(255)：
    // 超长先 400，避免 MySQL 1406 变 500
    if code.chars().count() > 64 {
        return Err(AppError::BadRequest("编码最长 64 位".into()));
    }
    if name.chars().count() > 64 {
        return Err(AppError::BadRequest("名称最长 64 位".into()));
    }
    if p.remark.as_deref().unwrap_or("").chars().count() > 255 {
        return Err(AppError::BadRequest("备注最长 255 位".into()));
    }
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM roles WHERE code = ?")
        .bind(&code)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!("角色编码 {code} 已存在")));
    }
    let res = sqlx::query(
        "INSERT INTO roles (code, name, remark, created_by, updated_by) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&code)
    .bind(&name)
    .bind(p.remark.as_deref().unwrap_or(""))
    .bind(&auth.username)
    .bind(&auth.username)
    .execute(&state.db)
    .await;
    // 并发下 code 唯一键冲突兜底为 400（先查后插的竞态窗口）
    let id = match res {
        Ok(r) => r.last_insert_id() as i64,
        Err(e) if crate::routes::is_duplicate_key(&e) => {
            return Err(AppError::BadRequest(format!("角色编码 {code} 已存在")))
        }
        Err(e) => return Err(e.into()),
    };
    Ok(Json(get_role(&state.db, id).await?))
}

/// PUT /api/roles/{id}
async fn update_role(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<RoleInput>,
) -> AppResult<Json<RoleRow>> {
    require_perm(&auth, &state.db, "btn:permission:update").await?;
    let row = get_role(&state.db, id).await?;
    if row.is_system {
        return Err(AppError::Forbidden("系统内置角色不可修改".into()));
    }
    let name = p.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("名称不能为空".into()));
    }
    // 与 create_role 同口径：roles.name VARCHAR(64)、remark VARCHAR(255)，超长先 400
    if name.chars().count() > 64 {
        return Err(AppError::BadRequest("名称最长 64 位".into()));
    }
    if p.remark.as_deref().unwrap_or("").chars().count() > 255 {
        return Err(AppError::BadRequest("备注最长 255 位".into()));
    }
    sqlx::query("UPDATE roles SET name = ?, remark = ?, updated_by = ? WHERE id = ?")
        .bind(&name)
        .bind(p.remark.as_deref().unwrap_or(""))
        .bind(&auth.username)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Json(get_role(&state.db, id).await?))
}

/// DELETE /api/roles/{id}
async fn delete_role(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    require_perm(&auth, &state.db, "btn:permission:delete").await?;
    // 单事务：角色读取、系统角色守卫、用户引用检查与删除原子化，
    // 防止"检查通过→并发分配用户→删除"竞态留下悬空 user_roles
    let mut tx = state.db.begin().await?;
    let row = get_role_tx(&mut tx, id).await?;
    if row.is_system {
        return Err(AppError::Forbidden("系统内置角色不可删除".into()));
    }
    // 角色被用户引用时禁止删除（与删除同一事务，锁住引用检查窗口）
    let used: Option<(i64,)> = sqlx::query_as("SELECT id FROM user_roles WHERE role_id = ? LIMIT 1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    if used.is_some() {
        return Err(AppError::BadRequest("该角色已分配给用户，请先解除分配".into()));
    }
    sqlx::query("DELETE FROM role_permissions WHERE role_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM roles WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// GET /api/roles/{id}/permissions —— 全量权限的三态映射（code → allow/deny/none）
async fn role_perms(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    require_perm(&auth, &state.db, "menu:permission:roles").await?;
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT p.code, rp.state FROM permissions p
         LEFT JOIN role_permissions rp ON rp.permission_id = p.id AND rp.role_id = ?
         ORDER BY p.sort_order, p.id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let mut map = serde_json::Map::new();
    for (code, st) in rows {
        map.insert(code, Value::String(st.unwrap_or_else(|| "none".to_string())));
    }
    Ok(Json(Value::Object(map)))
}

#[derive(Debug, Deserialize)]
pub struct SetPerms {
    /// code → allow / deny / none
    pub states: std::collections::HashMap<String, String>,
}

/// PUT /api/roles/{id}/permissions —— 整体替换角色权限三态
async fn set_role_perms(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<SetPerms>,
) -> AppResult<Json<Value>> {
    require_perm(&auth, &state.db, "btn:permission:update").await?;
    let role = get_role(&state.db, id).await?;
    // 大小写不敏感判定 admin（与 load_user_perms 的 ci 排序规则口径一致，
    // 防库中出现 code 大小写变体时绕过"admin 无需配置"守卫）
    if role.code.eq_ignore_ascii_case("admin") {
        return Err(AppError::Forbidden("admin 角色拥有全部权限，无需配置".into()));
    }

    // 校验编码与状态值
    let valid: Vec<(String,)> = sqlx::query_as("SELECT code FROM permissions").fetch_all(&state.db).await?;
    let valid: std::collections::HashSet<String> = valid.into_iter().map(|r| r.0).collect();
    for (c, s) in &p.states {
        if !valid.contains(c) {
            return Err(AppError::BadRequest(format!("未知权限编码 {c}")));
        }
        if !["allow", "deny", "none"].contains(&s.as_str()) {
            return Err(AppError::BadRequest(format!("非法权限状态 {s}")));
        }
    }

    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM role_permissions WHERE role_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (c, s) in &p.states {
        if s == "none" {
            continue;
        }
        let res = sqlx::query(
            "INSERT INTO role_permissions (role_id, permission_id, state)
             SELECT ?, id, ? FROM permissions WHERE code = ?",
        )
        .bind(id)
        .bind(s)
        .bind(c)
        .execute(&mut *tx)
        .await;
        // 角色在并发窗口被删除（或权限编码失效）触发外键 1452：映射 400 而非 500
        if let Err(e) = res {
            if crate::routes::is_fk_violation(&e) {
                return Err(AppError::BadRequest("角色不存在或已被删除".into()));
            }
            return Err(e.into());
        }
    }
    tx.commit().await?;

    Ok(Json(Value::Object(p.states.into_iter().map(|(k, v)| (k, Value::String(v))).collect())))
}

async fn get_role(db: &MySqlPool, id: i64) -> AppResult<RoleRow> {
    sqlx::query_as::<_, RoleRow>(
        "SELECT id, code, name, remark, is_system, created_by, updated_by,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM roles WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| AppError::NotFound("角色不存在".into()))
}

/// 事务版 get_role：供 delete_role 在事务内读取角色（与后续删除原子）
async fn get_role_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::mysql::MySql>,
    id: i64,
) -> AppResult<RoleRow> {
    sqlx::query_as::<_, RoleRow>(
        "SELECT id, code, name, remark, is_system, created_by, updated_by,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM roles WHERE id = ? FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| AppError::NotFound("角色不存在".into()))
}
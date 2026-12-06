use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::{hash_password, issue_token, verify_password, AuthUser};
use crate::error::{AppError, AppResult};
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", axum::routing::post(login))
        .route("/me", get(me))
        .route("/bootstrap", get(bootstrap))
        .route("/register", axum::routing::post(register))
}

/// GET /api/auth/bootstrap —— 系统是否处于初始状态（无任何用户）
async fn bootstrap(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;
    Ok(Json(json!({ "needs_init": count == 0 })))
}

#[derive(Debug, Deserialize)]
pub struct RegisterPayload {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

/// POST /api/auth/register —— 仅当系统没有任何用户时允许，首个用户成为管理员
async fn register(
    State(state): State<AppState>,
    Json(payload): Json<RegisterPayload>,
) -> AppResult<Json<LoginResponse>> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;
    if count > 0 {
        return Err(AppError::Forbidden("系统已存在用户，无法重复初始化".into()));
    }

    let username = payload.username.trim().to_string();
    if username.is_empty() {
        return Err(AppError::BadRequest("用户名不能为空".into()));
    }
    if payload.password.len() < 6 {
        return Err(AppError::BadRequest("密码至少 6 位".into()));
    }

    let hash = hash_password(&payload.password)?;
    let id = sqlx::query(
        "INSERT INTO users (username, password_hash, display_name, role) VALUES (?, ?, ?, 'admin')",
    )
    .bind(&username)
    .bind(hash)
    .bind(payload.display_name.as_deref().unwrap_or(""))
    .execute(&state.db)
    .await?
    .last_insert_id() as i64;

    // 首个用户绑定 admin 角色
    if let Some(rid) = sqlx::query_as::<_, (i64,)>("SELECT id FROM roles WHERE code = 'admin'")
        .fetch_optional(&state.db)
        .await?
    {
        sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
            .bind(id)
            .bind(rid.0)
            .execute(&state.db)
            .await?;
    }
    let token = issue_token(id, &username, "admin")?;
    Ok(Json(LoginResponse {
        token,
        user: UserInfo {
            id,
            username,
            display_name: payload.display_name.unwrap_or_default(),
            role: "admin".to_string(),
            roles: vec!["admin".to_string()],
            permissions: vec![],
            is_admin: true,
        },
    }))
}

#[derive(Debug, Deserialize)]
pub struct LoginPayload {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub user: UserInfo,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: String,
}

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub roles: Vec<String>,
    pub permissions: Vec<String>,
    pub is_admin: bool,
}

impl From<UserRow> for UserInfo {
    fn from(r: UserRow) -> Self {
        let is_admin = r.role == "admin";
        UserInfo {
            id: r.id,
            username: r.username,
            display_name: r.display_name,
            role: r.role,
            roles: vec![],
            permissions: vec![],
            is_admin,
        }
    }
}

/// POST /api/auth/login
async fn login(
    State(state): State<AppState>,
    Json(payload): Json<LoginPayload>,
) -> AppResult<Json<LoginResponse>> {
    let username = payload.username.trim().to_string();
    if username.is_empty() || payload.password.is_empty() {
        return Err(AppError::BadRequest("用户名和密码不能为空".into()));
    }

    let row: Option<UserRow> =
        sqlx::query_as("SELECT id, username, display_name, role FROM users WHERE username = ?")
            .bind(&username)
            .fetch_optional(&state.db)
            .await?;

    let row = row.ok_or_else(|| AppError::Unauthorized("用户名或密码错误".into()))?;

    let hash: (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
        .bind(row.id)
        .fetch_one(&state.db)
        .await?;

    if !verify_password(&payload.password, &hash.0) {
        return Err(AppError::Unauthorized("用户名或密码错误".into()));
    }

    let token = issue_token(row.id, &row.username, &row.role)?;
    let (is_admin, perms) = crate::routes::rbac::load_user_perms(&state.db, row.id).await?;
    let role_codes: Vec<(String,)> =
        sqlx::query_as("SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?")
            .bind(row.id)
            .fetch_all(&state.db)
            .await?;
    let info = crate::routes::auth::UserInfo {
        id: row.id,
        username: row.username,
        display_name: row.display_name,
        role: row.role,
        roles: role_codes.into_iter().map(|r| r.0).collect(),
        permissions: perms,
        is_admin,
    };
    Ok(Json(LoginResponse { token, user: info }))
}

/// GET /api/auth/me —— 当前登录用户信息
async fn me(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<UserInfo>> {
    let row: Option<UserRow> =
        sqlx::query_as("SELECT id, username, display_name, role FROM users WHERE id = ?")
            .bind(auth.id)
            .fetch_optional(&state.db)
            .await?;
    let row = row.ok_or_else(|| AppError::Unauthorized("用户不存在".into()))?;
    let (is_admin, perms) = crate::routes::rbac::load_user_perms(&state.db, row.id).await?;
    let role_codes: Vec<(String,)> =
        sqlx::query_as("SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?")
            .bind(row.id)
            .fetch_all(&state.db)
            .await?;
    Ok(Json(crate::routes::auth::UserInfo {
        id: row.id,
        username: row.username,
        display_name: row.display_name,
        role: row.role,
        roles: role_codes.into_iter().map(|r| r.0).collect(),
        permissions: perms,
        is_admin,
    }))
}
use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::{hash_password, AuthUser};
use crate::error::{AppError, AppResult};
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", axum::routing::put(update))
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateUser {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUser {
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

fn valid_role(role: &str) -> bool {
    role == "admin" || role == "operator"
}

/// GET /api/users —— 用户列表（管理员）
async fn list(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Vec<UserRow>>> {
    auth.require_admin()?;
    let rows = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, display_name, role FROM users ORDER BY id",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

/// POST /api/users —— 创建用户（管理员）
async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(payload): Json<CreateUser>,
) -> AppResult<Json<UserRow>> {
    auth.require_admin()?;
    let username = payload.username.trim().to_string();
    if username.is_empty() || payload.password.len() < 6 {
        return Err(AppError::BadRequest("用户名不能为空，密码至少 6 位".into()));
    }
    let role = payload.role.as_deref().unwrap_or("operator").to_string();
    if !valid_role(&role) {
        return Err(AppError::BadRequest("role 只能是 admin 或 operator".into()));
    }

    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE username = ?")
        .bind(&username)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!("用户名 {username} 已存在")));
    }

    let hash = hash_password(&payload.password)?;
    let id = sqlx::query(
        "INSERT INTO users (username, password_hash, display_name, role) VALUES (?, ?, ?, ?)",
    )
    .bind(&username)
    .bind(hash)
    .bind(payload.display_name.as_deref().unwrap_or(""))
    .bind(&role)
    .execute(&state.db)
    .await?
    .last_insert_id() as i64;

    get_one(&state, id).await
}

/// PUT /api/users/{id} —— 修改显示名/角色/重置密码（管理员）
async fn update(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateUser>,
) -> AppResult<Json<UserRow>> {
    auth.require_admin()?;

    let target: UserRow = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, display_name, role FROM users WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("用户 {id} 不存在")))?;

    // 防止把自己降级导致无人能管理
    if id == auth.id && payload.role.as_deref().is_some_and(|r| r != "admin") {
        return Err(AppError::BadRequest("不能取消自己的管理员权限".into()));
    }

    if let Some(role) = payload.role.as_deref() {
        if !valid_role(role) {
            return Err(AppError::BadRequest("role 只能是 admin 或 operator".into()));
        }
        sqlx::query("UPDATE users SET role = ? WHERE id = ?")
            .bind(role)
            .bind(id)
            .execute(&state.db)
            .await?;
    }
    if let Some(name) = payload.display_name.as_deref() {
        sqlx::query("UPDATE users SET display_name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&state.db)
            .await?;
    }
    if let Some(password) = payload.password.as_deref() {
        if password.len() < 6 {
            return Err(AppError::BadRequest("密码至少 6 位".into()));
        }
        let hash = hash_password(password)?;
        sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
            .bind(hash)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    let _ = target;
    get_one(&state, id).await
}

async fn get_one(state: &AppState, id: i64) -> AppResult<Json<UserRow>> {
    let row: UserRow = sqlx::query_as::<_, UserRow>(
        "SELECT id, username, display_name, role FROM users WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("用户 {id} 不存在")))?;
    Ok(Json(row))
}
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::{issue_token, verify_password, AuthUser};
use crate::error::{AppError, AppResult};
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", axum::routing::post(login))
        .route("/me", get(me))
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
}

impl From<UserRow> for UserInfo {
    fn from(r: UserRow) -> Self {
        UserInfo {
            id: r.id,
            username: r.username,
            display_name: r.display_name,
            role: r.role,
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
    Ok(Json(LoginResponse {
        token,
        user: row.into(),
    }))
}

/// GET /api/auth/me —— 当前登录用户信息
async fn me(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<UserInfo>> {
    let row: Option<UserRow> =
        sqlx::query_as("SELECT id, username, display_name, role FROM users WHERE id = ?")
            .bind(auth.id)
            .fetch_optional(&state.db)
            .await?;
    let row = row.ok_or_else(|| AppError::Unauthorized("用户不存在".into()))?;
    Ok(Json(row.into()))
}
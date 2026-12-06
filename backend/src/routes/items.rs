use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).put(update).delete(remove))
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
pub struct Item {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub quantity: i32,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateItem {
    pub name: String,
    pub description: Option<String>,
    #[serde(default)]
    pub quantity: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateItem {
    pub name: Option<String>,
    pub description: Option<String>,
    pub quantity: Option<i32>,
}

/// GET /api/items —— 列表
async fn list(State(state): State<AppState>) -> AppResult<Json<Vec<Item>>> {
    let items = sqlx::query_as::<_, Item>(
        "SELECT id, name, description, quantity,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM items ORDER BY id DESC LIMIT 100",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(Json(items))
}

/// GET /api/items/:id
async fn get_one(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Item>> {
    let item = sqlx::query_as::<_, Item>(
        "SELECT id, name, description, quantity,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM items WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("条目 {id} 不存在")))?;
    Ok(Json(item))
}

/// POST /api/items
async fn create(
    State(state): State<AppState>,
    Json(payload): Json<CreateItem>,
) -> AppResult<Json<Item>> {
    if payload.name.trim().is_empty() {
        return Err(AppError::BadRequest("name 不能为空".into()));
    }
    let quantity = payload.quantity.unwrap_or(0);
    let id = sqlx::query("INSERT INTO items (name, description, quantity) VALUES (?, ?, ?)")
        .bind(payload.name.trim())
        .bind(payload.description.as_deref())
        .bind(quantity)
        .execute(&state.db)
        .await?
        .last_insert_id() as i64;
    get_one(State(state), Path(id)).await
}

/// PUT /api/items/:id
async fn update(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateItem>,
) -> AppResult<Json<Item>> {
    // 确认存在
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM items WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound(format!("条目 {id} 不存在")));
    }

    sqlx::query(
        "UPDATE items SET
            name = COALESCE(?, name),
            description = COALESCE(?, description),
            quantity = COALESCE(?, quantity)
         WHERE id = ?",
    )
    .bind(payload.name.as_deref().map(str::trim))
    .bind(payload.description.as_deref())
    .bind(payload.quantity)
    .bind(id)
    .execute(&state.db)
    .await?;

    get_one(State(state), Path(id)).await
}

/// DELETE /api/items/:id
async fn remove(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<axum::http::StatusCode> {
    let result = sqlx::query("DELETE FROM items WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("条目 {id} 不存在")));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}
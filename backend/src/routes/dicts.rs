use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/types", get(types))
        .route("/{id}", axum::routing::put(update).delete(remove))
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct DictItem {
    pub id: i64,
    pub dict_type: String,
    pub code: String,
    pub label: String,
    pub sort_order: i32,
    pub remark: String,
}

#[derive(Debug, Deserialize)]
pub struct DictInput {
    pub dict_type: String,
    pub code: String,
    pub label: String,
    #[serde(default)]
    pub sort_order: Option<i32>,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Filter {
    #[serde(default)]
    pub r#type: Option<String>,
}

/// GET /api/dicts?type= —— 字典项列表（可按类型筛选）
async fn list(
    _auth: AuthUser,
    State(state): State<AppState>,
    Query(f): Query<Filter>,
) -> AppResult<Json<Vec<DictItem>>> {
    let rows = match f.r#type.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => {
            sqlx::query_as::<_, DictItem>(
                "SELECT id, dict_type, code, label, sort_order, remark FROM dict_items
                 WHERE dict_type = ? ORDER BY sort_order, id",
            )
            .bind(t)
            .fetch_all(&state.db)
            .await?
        }
        None => {
            sqlx::query_as::<_, DictItem>(
                "SELECT id, dict_type, code, label, sort_order, remark FROM dict_items
                 ORDER BY dict_type, sort_order, id",
            )
            .fetch_all(&state.db)
            .await?
        }
    };
    Ok(Json(rows))
}

/// GET /api/dicts/types —— 已有字典类型列表
async fn types(_auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Vec<String>>> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT DISTINCT dict_type FROM dict_items ORDER BY dict_type")
            .fetch_all(&state.db)
            .await?;
    Ok(Json(rows.into_iter().map(|r| r.0).collect()))
}

/// POST /api/dicts
async fn create(
    _auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<DictInput>,
) -> AppResult<Json<DictItem>> {
    let (dict_type, code, label) = validate(&p)?;
    let exists: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM dict_items WHERE dict_type = ? AND code = ?")
            .bind(&dict_type)
            .bind(&code)
            .fetch_optional(&state.db)
            .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!(
            "字典类型 {dict_type} 下编码 {code} 已存在"
        )));
    }

    let id = sqlx::query(
        "INSERT INTO dict_items (dict_type, code, label, sort_order, remark) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&dict_type)
    .bind(&code)
    .bind(&label)
    .bind(p.sort_order.unwrap_or(0))
    .bind(p.remark.as_deref().unwrap_or(""))
    .execute(&state.db)
    .await?
    .last_insert_id() as i64;

    get_one(&state, id).await
}

/// PUT /api/dicts/{id}
async fn update(
    _auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<DictInput>,
) -> AppResult<Json<DictItem>> {
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM dict_items WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound(format!("字典项 {id} 不存在")));
    }
    let (dict_type, code, label) = validate(&p)?;

    sqlx::query(
        "UPDATE dict_items SET dict_type = ?, code = ?, label = ?, sort_order = ?, remark = ? WHERE id = ?",
    )
    .bind(&dict_type)
    .bind(&code)
    .bind(&label)
    .bind(p.sort_order.unwrap_or(0))
    .bind(p.remark.as_deref().unwrap_or(""))
    .bind(id)
    .execute(&state.db)
    .await?;

    get_one(&state, id).await
}

/// DELETE /api/dicts/{id}
async fn remove(
    _auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    let result = sqlx::query("DELETE FROM dict_items WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("字典项 {id} 不存在")));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

fn validate(p: &DictInput) -> AppResult<(String, String, String)> {
    let dict_type = p.dict_type.trim().to_string();
    let code = p.code.trim().to_string();
    let label = p.label.trim().to_string();
    if dict_type.is_empty() || code.is_empty() || label.is_empty() {
        return Err(AppError::BadRequest("类型、编码、名称均不能为空".into()));
    }
    Ok((dict_type, code, label))
}

async fn get_one(state: &AppState, id: i64) -> AppResult<Json<DictItem>> {
    let row: DictItem = sqlx::query_as::<_, DictItem>(
        "SELECT id, dict_type, code, label, sort_order, remark FROM dict_items WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("字典项 {id} 不存在")))?;
    Ok(Json(row))
}
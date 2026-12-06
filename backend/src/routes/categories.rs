use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::routes::rbac::require_perm;
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", axum::routing::put(update).delete(remove))
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub level: i32,
    pub parent_id: Option<i64>,
    pub parent_name: Option<String>,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

const SELECT_ALL: &str = "SELECT c.id, c.name, c.level, c.parent_id, p.name AS parent_name,
        c.created_by, c.updated_by,
        DATE_FORMAT(c.created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
        DATE_FORMAT(c.updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
    FROM categories c LEFT JOIN categories p ON p.id = c.parent_id";

#[derive(Debug, Deserialize)]
pub struct CatInput {
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<i64>,
}

/// GET /api/categories —— 全量分类（前端组树）
async fn list(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<Vec<Category>>> {
    require_perm(&auth, &state.db, "menu:categories").await?;
    let rows = sqlx::query_as::<_, Category>(&format!("{SELECT_ALL} ORDER BY c.level, c.id"))
        .fetch_all(&state.db)
        .await?;
    Ok(Json(rows))
}

async fn check_sibling_dup(
    state: &AppState,
    name: &str,
    parent_id: Option<i64>,
    exclude_id: Option<i64>,
) -> AppResult<()> {
    let sql = match exclude_id {
        Some(_) => "SELECT id FROM categories WHERE name = ? AND parent_id <=> ? AND id <> ?",
        None => "SELECT id FROM categories WHERE name = ? AND parent_id <=> ?",
    };
    let mut q = sqlx::query_as::<_, (i64,)>(sql).bind(name).bind(parent_id);
    if let Some(e) = exclude_id {
        q = q.bind(e);
    }
    let row: Option<(i64,)> = q.fetch_optional(&state.db).await?;
    if row.is_some() {
        return Err(AppError::BadRequest("同级下已存在同名分类".into()));
    }
    Ok(())
}

/// POST /api/categories —— 新建分类（level 由上级推导）
async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<CatInput>,
) -> AppResult<Json<Category>> {
    require_perm(&auth, &state.db, "btn:categories:create").await?;
    let name = p.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("分类名称不能为空".into()));
    }
    let level = match p.parent_id {
        Some(pid) => {
            let pl: Option<(i32,)> = sqlx::query_as("SELECT level FROM categories WHERE id = ?")
                .bind(pid)
                .fetch_optional(&state.db)
                .await?;
            let (pl,) = pl.ok_or_else(|| AppError::NotFound("上级分类不存在".into()))?;
            if pl >= 3 {
                return Err(AppError::BadRequest("最多支持三级分类".into()));
            }
            pl + 1
        }
        None => 1,
    };
    check_sibling_dup(&state, &name, p.parent_id, None).await?;
    let id = sqlx::query(
        "INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(level)
    .bind(p.parent_id)
    .bind(&auth.username)
    .bind(&auth.username)
    .execute(&state.db)
    .await?
    .last_insert_id() as i64;
    get_one(&state, id).await
}

/// PUT /api/categories/{id} —— 改名
async fn update(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<CatInput>,
) -> AppResult<Json<Category>> {
    require_perm(&auth, &state.db, "btn:categories:update").await?;
    let name = p.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("分类名称不能为空".into()));
    }
    let cur: Option<(i64,)> = sqlx::query_as("SELECT id FROM categories WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if cur.is_none() {
        return Err(AppError::NotFound("分类不存在".into()));
    }
    check_sibling_dup(&state, &name, p.parent_id, Some(id)).await?;
    sqlx::query("UPDATE categories SET name = ?, updated_by = ? WHERE id = ?")
        .bind(&name)
        .bind(&auth.username)
        .bind(id)
        .execute(&state.db)
        .await?;
    get_one(&state, id).await
}

/// DELETE /api/categories/{id} —— 有子分类时禁止删除
async fn remove(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    require_perm(&auth, &state.db, "btn:categories:delete").await?;
    let kids: Option<(i64,)> = sqlx::query_as("SELECT id FROM categories WHERE parent_id = ? LIMIT 1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if kids.is_some() {
        return Err(AppError::BadRequest("该分类下还有子分类，请先删除子分类".into()));
    }
    let result = sqlx::query("DELETE FROM categories WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("分类不存在".into()));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

async fn get_one(state: &AppState, id: i64) -> AppResult<Json<Category>> {
    let row = sqlx::query_as::<_, Category>(&format!("{SELECT_ALL} WHERE c.id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("分类不存在".into()))?;
    Ok(Json(row))
}

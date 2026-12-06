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
        .route("/{id}", axum::routing::put(update).delete(remove))
}

const FIELDS: &str = "id, code, name, unit, spec, category, purchase_price, sale_price, status, remark,
    DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
    DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at";

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct Product {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub unit: String,
    pub spec: String,
    pub category: String,
    pub purchase_price: f64,
    pub sale_price: f64,
    pub status: String,
    pub remark: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ProductInput {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub spec: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub purchase_price: Option<f64>,
    #[serde(default)]
    pub sale_price: Option<f64>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub remark: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Search {
    #[serde(default)]
    pub q: Option<String>,
}

/// GET /api/products?q= —— 商品列表（支持编码/名称模糊搜索）
async fn list(
    _auth: AuthUser,
    State(state): State<AppState>,
    Query(q): Query<Search>,
) -> AppResult<Json<Vec<Product>>> {
    let like = format!("%{}%", q.q.as_deref().unwrap_or(""));
    let sql = format!("SELECT {FIELDS} FROM products WHERE code LIKE ? OR name LIKE ? ORDER BY id DESC LIMIT 200");
    let rows = sqlx::query_as::<_, Product>(&sql)
        .bind(&like)
        .bind(&like)
        .fetch_all(&state.db)
        .await?;
    Ok(Json(rows))
}

/// POST /api/products
async fn create(
    _auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<ProductInput>,
) -> AppResult<Json<Product>> {
    let code = p.code.trim().to_string();
    let name = p.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(AppError::BadRequest("编码和名称不能为空".into()));
    }
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE code = ?")
        .bind(&code)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!("商品编码 {code} 已存在")));
    }

    let id = sqlx::query(
        "INSERT INTO products (code, name, unit, spec, category, purchase_price, sale_price, status, remark)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&code)
    .bind(&name)
    .bind(p.unit.as_deref().unwrap_or(""))
    .bind(p.spec.as_deref().unwrap_or(""))
    .bind(p.category.as_deref().unwrap_or(""))
    .bind(p.purchase_price.unwrap_or(0.0))
    .bind(p.sale_price.unwrap_or(0.0))
    .bind(p.status.as_deref().unwrap_or("active"))
    .bind(p.remark.as_deref())
    .execute(&state.db)
    .await?
    .last_insert_id() as i64;

    get_one(&state, id).await
}

/// PUT /api/products/{id}
async fn update(
    _auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<ProductInput>,
) -> AppResult<Json<Product>> {
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_none() {
        return Err(AppError::NotFound(format!("商品 {id} 不存在")));
    }
    let code = p.code.trim().to_string();
    if code.is_empty() || p.name.trim().is_empty() {
        return Err(AppError::BadRequest("编码和名称不能为空".into()));
    }

    sqlx::query(
        "UPDATE products SET code = ?, name = ?, unit = ?, spec = ?, category = ?,
            purchase_price = ?, sale_price = ?, status = ?, remark = ?
         WHERE id = ?",
    )
    .bind(&code)
    .bind(p.name.trim())
    .bind(p.unit.as_deref().unwrap_or(""))
    .bind(p.spec.as_deref().unwrap_or(""))
    .bind(p.category.as_deref().unwrap_or(""))
    .bind(p.purchase_price.unwrap_or(0.0))
    .bind(p.sale_price.unwrap_or(0.0))
    .bind(p.status.as_deref().unwrap_or("active"))
    .bind(p.remark.as_deref())
    .bind(id)
    .execute(&state.db)
    .await?;

    get_one(&state, id).await
}

/// DELETE /api/products/{id}
async fn remove(
    _auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    let result = sqlx::query("DELETE FROM products WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("商品 {id} 不存在")));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

async fn get_one(state: &AppState, id: i64) -> AppResult<Json<Product>> {
    let sql = format!("SELECT {FIELDS} FROM products WHERE id = ?");
    let row: Product = sqlx::query_as::<_, Product>(&sql)
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("商品 {id} 不存在")))?;
    Ok(Json(row))
}
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::AppState;

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct Unit {
    pub id: i64,
    pub name: String,
    pub unit_type: String,
    pub base_rate: Option<f64>,
    pub source: String,
    pub alias: String,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Filter {
    #[serde(default)]
    pub r#type: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UnitInput {
    pub name: String,
    #[serde(default)]
    pub unit_type: Option<String>,
    #[serde(default)]
    pub alias: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Convert {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub qty: Option<f64>,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/convert", get(convert))
        .route("/import", post(import))
        .route("/{id}", axum::routing::put(update).delete(remove))
}

/// GET /api/units?type= —— 单位列表（可按 计重/计数 筛选）
async fn list(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(f): Query<Filter>,
) -> AppResult<Json<Vec<Unit>>> {
    // 数据权限：all=全部 / own=仅本人创建 / none=不可见
    let scope = crate::routes::rbac::units_scope(&state.db, auth.id).await?;
    if scope == "none" {
        return Ok(Json(vec![]));
    }
    let mut clauses: Vec<&str> = Vec::new();
    let mut binds: Vec<String> = Vec::new();
    if let Some(t) = f.r#type.as_deref().filter(|t| !t.is_empty()) {
        clauses.push("unit_type = ?");
        binds.push(t.to_string());
    }
    if scope == "own" {
        clauses.push("created_by = ?");
        binds.push(auth.username.clone());
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT id, name, unit_type, base_rate, source, alias, created_by, updated_by,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM units {where_sql} ORDER BY id"
    );
    let mut q = sqlx::query_as::<_, Unit>(&sql);
    for b in &binds {
        q = q.bind(b);
    }
    let rows = q.fetch_all(&state.db).await?;
    Ok(Json(rows))
}

/// POST /api/units —— 仅可新增计数单位（计重单位系统内置）
async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<UnitInput>,
) -> AppResult<Json<Unit>> {
    crate::routes::rbac::require_perm(&auth, &state.db, "btn:units:create").await?;
    if p.unit_type.as_deref().is_some_and(|t| t != "count") {
        return Err(AppError::BadRequest("计重单位由系统内置，不可新增".into()));
    }
    let name = p.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("名称不能为空".into()));
    }
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM units WHERE name = ?")
        .bind(&name)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!("单位 {name} 已存在")));
    }

    let id = sqlx::query(
        "INSERT INTO units (name, unit_type, source, alias, created_by, updated_by)
         VALUES (?, 'count', 'custom', ?, ?, ?)",
    )
    .bind(&name)
    .bind(p.alias.as_deref().unwrap_or(""))
    .bind(&auth.username)
    .bind(&auth.username)
    .execute(&state.db)
    .await?
    .last_insert_id() as i64;

    get_one(&state, id).await
}

/// PUT /api/units/{id} —— 系统内置单位不可修改
async fn update(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<UnitInput>,
) -> AppResult<Json<Unit>> {
    crate::routes::rbac::require_perm(&auth, &state.db, "btn:units:update").await?;
    let row: Unit = fetch_one(&state, id).await?;
    if row.source == "system" {
        return Err(AppError::Forbidden("系统内置单位不可修改".into()));
    }
    let name = p.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("名称不能为空".into()));
    }

    sqlx::query("UPDATE units SET name = ?, alias = ?, updated_by = ? WHERE id = ?")
        .bind(&name)
        .bind(p.alias.as_deref().unwrap_or(""))
        .bind(&auth.username)
        .bind(id)
        .execute(&state.db)
        .await?;
    get_one(&state, id).await
}

/// DELETE /api/units/{id} —— 系统内置单位不可删除
async fn remove(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    crate::routes::rbac::require_perm(&auth, &state.db, "btn:units:delete").await?;
    let row: Unit = fetch_one(&state, id).await?;
    if row.source == "system" {
        return Err(AppError::Forbidden("系统内置单位不可删除".into()));
    }
    let used: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE unit = ? LIMIT 1")
        .bind(&row.name)
        .fetch_optional(&state.db)
        .await?;
    if used.is_some() {
        return Err(AppError::BadRequest(format!(
            "单位「{}」已被商品使用，不可删除",
            row.name
        )));
    }
    sqlx::query("DELETE FROM units WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// POST /api/units/import —— Excel 导入单位
#[derive(Debug, Deserialize)]
pub struct ImportItem {
    pub name: String,
    #[serde(default)]
    pub alias: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ImportPayload {
    pub items: Vec<ImportItem>,
}

#[derive(Debug, Serialize)]
pub struct FailedRow {
    pub row: usize,
    pub cols: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct ImportResult {
    pub total: usize,
    pub created: usize,
    pub failed: Vec<FailedRow>,
}

async fn import(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<ImportPayload>,
) -> AppResult<Json<ImportResult>> {
    crate::routes::rbac::require_perm(&auth, &state.db, "btn:units:import").await?;

    let existing: Vec<(String,)> = sqlx::query_as("SELECT name FROM units").fetch_all(&state.db).await?;
    let mut seen: std::collections::HashSet<String> = existing.into_iter().map(|r| r.0).collect();

    let mut result = ImportResult {
        total: p.items.len(),
        created: 0,
        failed: vec![],
    };

    for (i, item) in p.items.iter().enumerate() {
        let name = item.name.trim().to_string();
        let alias = item.alias.as_deref().unwrap_or("").trim().to_string();
        if name.is_empty() {
            result.failed.push(FailedRow {
                row: i + 1,
                cols: vec![name, alias],
                reason: "名称（必填）未填写".into(),
            });
            continue;
        }
        if !seen.insert(name.clone()) {
            result.failed.push(FailedRow {
                row: i + 1,
                cols: vec![name, alias],
                reason: "单位已存在".into(),
            });
            continue;
        }
        sqlx::query("INSERT INTO units (name, unit_type, base_rate, source, alias, created_by, updated_by)
             VALUES (?, 'count', 1, 'custom', ?, ?, ?)")
            .bind(&name)
            .bind(item.alias.as_deref().unwrap_or("").trim())
            .bind(&auth.username)
            .bind(&auth.username)
            .execute(&state.db)
            .await?;
        result.created += 1;
    }

    Ok(Json(result))
}

/// GET /api/units/convert?from=&to=&qty= —— 计重单位两两转换（系统内置换算率派生）
async fn convert(
    _auth: AuthUser,
    State(state): State<AppState>,
    Query(q): Query<Convert>,
) -> AppResult<Json<Value>> {
    let qty = q.qty.unwrap_or(1.0);

    let from: Unit = sqlx::query_as::<_, Unit>(
        "SELECT id, name, unit_type, base_rate, source, alias, created_by, updated_by,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM units WHERE name = ?",
    )
    .bind(&q.from)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("单位 {} 不存在", q.from)))?;

    let to: Unit = sqlx::query_as::<_, Unit>(
        "SELECT id, name, unit_type, base_rate, source, alias, created_by, updated_by,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM units WHERE name = ?",
    )
    .bind(&q.to)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("单位 {} 不存在", q.to)))?;

    match (from.base_rate, to.base_rate) {
        (Some(fr), Some(tr)) => {
            let result = qty * fr / tr;
            let result = (result * 1e6).round() / 1e6; // 最多 6 位小数
            Ok(Json(json!({
                "from": q.from, "to": q.to, "qty": qty, "result": result,
            })))
        }
        _ => Err(AppError::BadRequest("仅计重单位之间可以转换".into())),
    }
}

async fn fetch_one(state: &AppState, id: i64) -> AppResult<Unit> {
    sqlx::query_as::<_, Unit>(
        "SELECT id, name, unit_type, base_rate, source, alias, created_by, updated_by,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM units WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("单位不存在".into()))
}

async fn get_one(state: &AppState, id: i64) -> AppResult<Json<Unit>> {
    Ok(Json(fetch_one(state, id).await?))
}
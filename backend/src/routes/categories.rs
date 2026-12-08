use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::routes::rbac::require_perm;
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/import", post(import))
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

/// GET /api/categories —— 分类列表（page/page_size 可选分页；不传时为全量，供前端组树）
async fn list(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(f): Query<crate::routes::PageQuery>,
) -> AppResult<Json<Value>> {
    require_perm(&auth, &state.db, "menu:categories").await?;
    if let Some((page, page_size)) = f.resolve()? {
        let (total,): (i64,) =
            sqlx::query_as(&format!("SELECT COUNT(*) FROM ({SELECT_ALL}) AS t"))
                .fetch_one(&state.db)
                .await?;
        let rows = sqlx::query_as::<_, Category>(&format!(
            "{SELECT_ALL} ORDER BY c.level, c.id LIMIT ? OFFSET ?"
        ))
        .bind(page_size)
        .bind((page - 1) * page_size)
        .fetch_all(&state.db)
        .await?;
        return Ok(Json(json!({ "items": rows, "total": total, "page": page, "page_size": page_size })));
    }
    let rows = sqlx::query_as::<_, Category>(&format!("{SELECT_ALL} ORDER BY c.level, c.id"))
        .fetch_all(&state.db)
        .await?;
    Ok(Json(json!(rows)))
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
    let res = sqlx::query(
        "INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(level)
    .bind(p.parent_id)
    .bind(&auth.username)
    .bind(&auth.username)
    .execute(&state.db)
    .await;
    // 同级同名唯一键兜底：并发下先查后插竞态时映射为 400
    let id = match res {
        Ok(r) => r.last_insert_id() as i64,
        Err(e) if crate::routes::is_duplicate_key(&e) => {
            return Err(AppError::BadRequest("同级下已存在同名分类".into()));
        }
        Err(e) => return Err(e.into()),
    };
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
    // update 不改 parent_id，查重须以库中真实 parent_id 为准（忽略请求体传入值）
    let cur: Option<(Option<i64>,)> = sqlx::query_as("SELECT parent_id FROM categories WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let (parent_id,) = cur.ok_or_else(|| AppError::NotFound("分类不存在".into()))?;
    check_sibling_dup(&state, &name, parent_id, Some(id)).await?;
    let res = sqlx::query("UPDATE categories SET name = ?, updated_by = ? WHERE id = ?")
        .bind(&name)
        .bind(&auth.username)
        .bind(id)
        .execute(&state.db)
        .await;
    // 同级同名唯一键兜底：并发下先查后改竞态时映射为 400
    if let Err(e) = res {
        if crate::routes::is_duplicate_key(&e) {
            return Err(AppError::BadRequest("同级下已存在同名分类".into()));
        }
        return Err(e.into());
    }
    get_one(&state, id).await
}

/// DELETE /api/categories/{id} —— 有子分类或已被商品引用时禁止删除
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
    // 分类被商品引用时禁止删除（products.category_id 无外键，应用层兜底）
    let used: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE category_id = ? LIMIT 1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if used.is_some() {
        return Err(AppError::BadRequest("该分类下还有商品，不可删除".into()));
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


/// POST /api/categories/import —— Excel 导入分类
#[derive(Debug, Deserialize)]
pub struct CatImportItem {
    pub name: String,
    #[serde(default)]
    pub parent: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CatImportPayload {
    pub items: Vec<CatImportItem>,
}

#[derive(Debug, Serialize)]
pub struct CatFailedRow {
    pub row: usize,
    pub cols: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct CatImportResult {
    pub total: usize,
    pub created: usize,
    pub failed: Vec<CatFailedRow>,
}

async fn import(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<CatImportPayload>,
) -> AppResult<Json<CatImportResult>> {
    crate::routes::rbac::require_perm(&auth, &state.db, "btn:categories:import").await?;

    // 现有分类：name -> (id, level)；同名多条视为不唯一
    let rows: Vec<(i64, String, i32, Option<i64>)> =
        sqlx::query_as("SELECT id, name, level, parent_id FROM categories")
            .fetch_all(&state.db)
            .await?;
    let mut by_name: std::collections::HashMap<String, Vec<(i64, i32, Option<i64>)>> =
        std::collections::HashMap::new();
    for (id, name, level, pid) in &rows {
        by_name.entry(name.clone()).or_default().push((*id, *level, *pid));
    }

    let mut seen: std::collections::HashSet<(String, Option<i64>)> = Default::default();
    let mut result = CatImportResult {
        total: p.items.len(),
        created: 0,
        failed: vec![],
    };

    // 整体事务：任一行 SQL 出错则全部回滚，避免半截导入
    let mut tx = state.db.begin().await?;
    for (i, item) in p.items.iter().enumerate() {
        let name = item.name.trim().to_string();
        let parent = item.parent.as_deref().map(str::trim).unwrap_or("").to_string();
        let cols = vec![name.clone(), parent.clone()];
        if name.is_empty() {
            result.failed.push(CatFailedRow { row: i + 1, cols, reason: "名称（必填）未填写".into() });
            continue;
        }
        // 解析上级
        let (parent_id, level) = if parent.is_empty() {
            (None, 1)
        } else {
            match by_name.get(&parent) {
                None => {
                    result.failed.push(CatFailedRow { row: i + 1, cols, reason: format!("上级分类「{parent}」不存在") });
                    continue;
                }
                Some(v) if v.len() > 1 => {
                    result.failed.push(CatFailedRow { row: i + 1, cols, reason: format!("上级分类「{parent}」名称不唯一") });
                    continue;
                }
                Some(v) => {
                    let (_, pl, _) = v[0];
                    if pl >= 3 {
                        result.failed.push(CatFailedRow { row: i + 1, cols, reason: "最多支持三级分类".into() });
                        continue;
                    }
                    (Some(v[0].0), pl + 1)
                }
            }
        };
        let key = (name.clone(), parent_id);
        if !seen.insert(key.clone()) {
            result.failed.push(CatFailedRow { row: i + 1, cols, reason: "文件内同级名称重复".into() });
            continue;
        }
        let dup = rows.iter().any(|(_id, n, _, pid)| n == &name && *pid == parent_id);
        if dup {
            result.failed.push(CatFailedRow { row: i + 1, cols, reason: "同级下已存在同名分类".into() });
            continue;
        }
        let ins = sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)")
            .bind(&name)
            .bind(level)
            .bind(parent_id)
            .bind(&auth.username)
            .bind(&auth.username)
            .execute(&mut *tx)
            .await;
        // 同级同名唯一键兜底：并发下竞态冲突按行记录失败，不影响其余行
        if let Err(e) = ins {
            if crate::routes::is_duplicate_key(&e) {
                result.failed.push(CatFailedRow { row: i + 1, cols, reason: "同级下已存在同名分类".into() });
                continue;
            }
            return Err(e.into());
        }
        // 新分类加入名称索引，供后续行作为上级引用
        let new_id = ins.unwrap().last_insert_id() as i64;
        by_name.entry(name.clone()).or_default().push((new_id, level, parent_id));
        result.created += 1;
    }
    tx.commit().await?;

    Ok(Json(result))
}

async fn get_one(state: &AppState, id: i64) -> AppResult<Json<Category>> {
    let row = sqlx::query_as::<_, Category>(&format!("{SELECT_ALL} WHERE c.id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("分类不存在".into()))?;
    Ok(Json(row))
}

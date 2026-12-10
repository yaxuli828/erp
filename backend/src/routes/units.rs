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
    #[serde(flatten)]
    pub page: crate::routes::PageQuery,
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
        // import 整包提交：显式抬高请求体上限至 10MB（axum 默认 2MB 会 413，Node 端无限制——对齐双端）
        .route(
            "/import",
            post(import).layer(axum::extract::DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route("/{id}", axum::routing::put(update).delete(remove))
}

/// GET /api/units?type= —— 单位列表（可按 计重/计数 筛选；page/page_size 可选分页）
async fn list(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(f): Query<Filter>,
) -> AppResult<Json<Value>> {
    // 菜单权限 + 登录态校验（token_version），并复用权限集合派生数据范围（避免二次查库）
    let (is_admin, perms) =
        crate::routes::rbac::require_perm_with(&auth, &state.db, "menu:units").await?;
    // 数据权限：all=全部 / own=仅本人创建 / none=不可见
    let scope = crate::routes::rbac::units_scope_from(is_admin, &perms);
    if scope == "none" {
        return Ok(Json(json!([])));
    }
    let mut clauses: Vec<&str> = Vec::new();
    let mut binds: Vec<String> = Vec::new();
    // type 先 trim 再判空（与 Node 端及 products.rs 对 q 的处理同口径）：
    // 纯空格视为不过滤；去首尾空格避免 NO PAD 排序规则下 ' weight ' 匹配不到 'weight'
    if let Some(t) = f.r#type.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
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
    let base_sql = format!(
        "SELECT id, name, unit_type, base_rate, source, alias, created_by, updated_by,
                DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM units {where_sql}"
    );
    // 分页：传 page_size 时返回 {items,total,page,page_size}
    if let Some((page, page_size)) = f.page.resolve()? {
        let count_sql = format!("SELECT COUNT(*) FROM ({base_sql}) AS t");
        let mut cq = sqlx::query_as::<_, (i64,)>(&count_sql);
        for b in &binds {
            cq = cq.bind(b);
        }
        let (total,): (i64,) = cq.fetch_one(&state.db).await?;
        let page_sql = format!("{base_sql} ORDER BY id LIMIT ? OFFSET ?");
        let mut q = sqlx::query_as::<_, Unit>(&page_sql);
        for b in &binds {
            q = q.bind(b);
        }
        q = q.bind(page_size).bind((page - 1) * page_size);
        let items = q.fetch_all(&state.db).await?;
        return Ok(Json(json!({ "items": items, "total": total, "page": page, "page_size": page_size })));
    }
    let all_sql = format!("{base_sql} ORDER BY id");
    let mut q = sqlx::query_as::<_, Unit>(&all_sql);
    for b in &binds {
        q = q.bind(b);
    }
    let rows = q.fetch_all(&state.db).await?;
    Ok(Json(json!(rows)))
}

/// POST /api/units —— 仅可新增计数单位（计重单位系统内置）
async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<UnitInput>,
) -> AppResult<Json<Unit>> {
    crate::routes::rbac::require_perm(&auth, &state.db, "btn:units:create").await?;
    // trim 后比较：前端/导入可能带空白，" count " 语义上就是计数单位
    if p.unit_type.as_deref().is_some_and(|t| t.trim() != "count") {
        return Err(AppError::BadRequest("计重单位由系统内置，不可新增".into()));
    }
    let name = p.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("名称不能为空".into()));
    }
    // 与同文件 update 同口径：units.name VARCHAR(64)、alias VARCHAR(255)，
    // 超长先 400，避免 MySQL 1406 变 500
    if name.chars().count() > 64 {
        return Err(AppError::BadRequest("名称最长 64 位".into()));
    }
    // 别名留空默认等于单位名称（展示层回退名落库，前端「按别名显示单位」无需特判）
    let alias = p.alias.as_deref().unwrap_or("").trim().to_string();
    let alias = if alias.is_empty() { name.clone() } else { alias };
    if alias.chars().count() > 255 {
        return Err(AppError::BadRequest("别名最长 255 位".into()));
    }
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM units WHERE name = ?")
        .bind(&name)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::BadRequest(format!("单位 {name} 已存在")));
    }

    let res = sqlx::query(
        "INSERT INTO units (name, unit_type, source, alias, created_by, updated_by)
         VALUES (?, 'count', 'custom', ?, ?, ?)",
    )
    .bind(&name)
    .bind(&alias)
    .bind(&auth.username)
    .bind(&auth.username)
    .execute(&state.db)
    .await;
    // 并发下 name 唯一键冲突兜底为 400（先查后插的竞态窗口）
    let id = match res {
        Ok(r) => r.last_insert_id() as i64,
        Err(e) if crate::routes::is_duplicate_key(&e) => {
            return Err(AppError::BadRequest(format!("单位 {name} 已存在")))
        }
        Err(e) => return Err(e.into()),
    };

    get_one(&state, id).await
}

/// PUT /api/units/{id} —— 系统内置单位不可修改；改名需查重且不得影响在用商品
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
    if name.chars().count() > 64 {
        return Err(AppError::BadRequest("名称最长 64 位".into()));
    }
    // 别名留空默认等于单位名称（与 create 同口径）
    let alias = p.alias.as_deref().unwrap_or("").trim().to_string();
    let alias = if alias.is_empty() { name.clone() } else { alias };
    if alias.chars().count() > 255 {
        return Err(AppError::BadRequest("别名最长 255 位".into()));
    }

    // 占用检查与改名在同一事务内 FOR UPDATE：商品按名称引用单位，
    // 改名会使在用商品的 unit 悬空并绕过删除防护，因此直接禁止。
    // 先锁单位自身行：与"商品创建/编辑引用该单位"（锁单位行）串行化，
    // 防止改名检查通过后商品并发写入旧单位名
    let mut tx = state.db.begin().await?;
    // 锁内重读名称/来源：事务外的 fetch_one 结果是过期快照——并发改名
    // （A→B 且有商品引用 B）后，若用旧名 A 做占用检查会落空并放行，造成悬空引用
    let locked: Option<(String, String)> =
        sqlx::query_as("SELECT name, source FROM units WHERE id = ? FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((cur_name, cur_source)) = locked else {
        return Err(AppError::NotFound("单位不存在".into()));
    };
    // source 同样以锁内实时值为准（事务外判定可能过期）
    if cur_source == "system" {
        return Err(AppError::Forbidden("系统内置单位不可修改".into()));
    }
    let dup: Option<(i64,)> = sqlx::query_as("SELECT id FROM units WHERE name = ? AND id <> ? LIMIT 1")
        .bind(&name)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    if dup.is_some() {
        return Err(AppError::BadRequest(format!("单位 {name} 已存在")));
    }
    // 占用检查只读不加锁：单位行锁已串行化"引用该单位的商品写入"（商品创建/编辑锁单位行），
    // 商品行锁多余且与 products 更新（分类→单位→商品行）形成锁序反转死锁环（H1）。
    // 占用来源两处：products.unit（基本单位）与 product_units from/to（多单位链，RESTRICT 外键）；
    // 漏查 product_units 会让链中单位删除/改名触发 1452→500（H2）
    let used_prod: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE unit = ? LIMIT 1")
        .bind(&cur_name)
        .fetch_optional(&mut *tx)
        .await?;
    let used_chain: Option<(i64,)> = sqlx::query_as(
        "SELECT product_id FROM product_units WHERE from_unit = ? OR to_unit = ? LIMIT 1",
    )
    .bind(&cur_name)
    .bind(&cur_name)
    .fetch_optional(&mut *tx)
    .await?;
    if used_chain.is_some() {
        return Err(AppError::BadRequest(
            "单位被商品多单位链引用，请先解除相关商品的多单位配置".into(),
        ));
    }
    if used_prod.is_some() && name != cur_name {
        return Err(AppError::BadRequest(format!(
            "单位「{}」已被商品使用，不可改名；请先调整相关商品的单位",
            cur_name
        )));
    }
    let res = sqlx::query("UPDATE units SET name = ?, alias = ?, updated_by = ? WHERE id = ?")
        .bind(&name)
        .bind(&alias)
        .bind(&auth.username)
        .bind(id)
        .execute(&mut *tx)
        .await;
    // 并发下 name 唯一键冲突兜底为 400
    if let Err(e) = res {
        if crate::routes::is_duplicate_key(&e) {
            return Err(AppError::BadRequest(format!("单位 {name} 已存在")));
        }
        return Err(e.into());
    }
    tx.commit().await?;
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
    // 占用检查与删除在同一事务内，收窄并发窗口；
    // 先锁单位自身行：与"商品创建/编辑引用该单位"（锁单位行）串行化
    let mut tx = state.db.begin().await?;
    // 锁内重读名称/来源：事务外的 fetch_one 结果是过期快照——并发改名后
    // 若用旧名做占用检查会落空并放行删除，造成引用悬空
    let locked: Option<(String, String)> =
        sqlx::query_as("SELECT name, source FROM units WHERE id = ? FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((cur_name, cur_source)) = locked else {
        return Err(AppError::NotFound("单位不存在".into()));
    };
    // source 同样以锁内实时值为准（事务外判定可能过期）
    if cur_source == "system" {
        return Err(AppError::Forbidden("系统内置单位不可删除".into()));
    }
    // 占用检查只读不加锁：单位行锁已串行化"引用该单位的商品写入"，商品行锁多余且是死锁环一环（H1）。
    // 占用来源两处：products.unit 与 product_units from/to（RESTRICT 外键，漏查会 1452→500，H2）
    let used_prod: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE unit = ? LIMIT 1")
        .bind(&cur_name)
        .fetch_optional(&mut *tx)
        .await?;
    let used_chain: Option<(i64,)> = sqlx::query_as(
        "SELECT product_id FROM product_units WHERE from_unit = ? OR to_unit = ? LIMIT 1",
    )
    .bind(&cur_name)
    .bind(&cur_name)
    .fetch_optional(&mut *tx)
    .await?;
    if used_chain.is_some() {
        return Err(AppError::BadRequest(
            "单位被商品多单位链引用，请先解除相关商品的多单位配置".into(),
        ));
    }
    if used_prod.is_some() {
        return Err(AppError::BadRequest(format!(
            "单位「{}」已被商品使用，不可删除",
            cur_name
        )));
    }
    sqlx::query("DELETE FROM units WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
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
    // units.name 为 ci 排序规则（大小写不敏感），去重须按小写归一，
    // 否则 "Kg"/"kg" 双双通过检查后撞唯一键导致整单回滚
    let mut seen: std::collections::HashSet<String> =
        existing.into_iter().map(|r| r.0.to_lowercase()).collect();

    let mut result = ImportResult {
        total: p.items.len(),
        created: 0,
        failed: vec![],
    };

    // 整体事务：任一行 SQL 出错则全部回滚，避免半截导入
    let mut tx = state.db.begin().await?;
    for (i, item) in p.items.iter().enumerate() {
        let name = item.name.trim().to_string();
        let alias_raw = item.alias.as_deref().unwrap_or("").trim().to_string();
        // 别名留空默认等于单位名称（与 create/update 同口径）
        let alias = if alias_raw.is_empty() { name.clone() } else { alias_raw.clone() };
        if name.is_empty() {
            result.failed.push(FailedRow {
                row: i + 1,
                cols: vec![name, alias],
                reason: "名称（必填）未填写".into(),
            });
            continue;
        }
        if name.chars().count() > 64 {
            result.failed.push(FailedRow {
                row: i + 1,
                cols: vec![name, alias],
                reason: "名称最长 64 位".into(),
            });
            continue;
        }
        if alias.chars().count() > 255 {
            result.failed.push(FailedRow {
                row: i + 1,
                cols: vec![name, alias],
                reason: "别名最长 255 位".into(),
            });
            continue;
        }
        if !seen.insert(name.to_lowercase()) {
            result.failed.push(FailedRow {
                row: i + 1,
                cols: vec![name, alias],
                reason: "单位已存在".into(),
            });
            continue;
        }
        let res = sqlx::query("INSERT INTO units (name, unit_type, base_rate, source, alias, created_by, updated_by)
             VALUES (?, 'count', 1, 'custom', ?, ?, ?)")
            .bind(&name)
            .bind(&alias)
            .bind(&auth.username)
            .bind(&auth.username)
            .execute(&mut *tx)
            .await;
        // 并发导入撞唯一键：按行失败而非整单回滚
        if let Err(e) = res {
            seen.remove(&name.to_lowercase());
            if crate::routes::is_duplicate_key(&e) {
                result.failed.push(FailedRow {
                    row: i + 1,
                    cols: vec![name, alias],
                    reason: "单位已存在".into(),
                });
                continue;
            }
            // 并发导入行序交错撞唯一索引 gap lock 可死锁：InnoDB 已回滚本单（数据无损），
            // 映射为可重试提示（与 categories import 一致）
            if crate::routes::is_deadlock(&e) {
                return Err(AppError::Internal(
                    "系统繁忙，请稍后重试（并发导入冲突，本次导入已回滚）".into(),
                ));
            }
            return Err(e.into());
        }
        result.created += 1;
    }
    // 死锁也可能在 commit 时才被 InnoDB 检出，同样映射为可重试提示
    if let Err(e) = tx.commit().await {
        if crate::routes::is_deadlock(&e) {
            return Err(AppError::Internal(
                "系统繁忙，请稍后重试（并发导入冲突，本次导入已回滚）".into(),
            ));
        }
        return Err(e.into());
    }

    Ok(Json(result))
}

/// GET /api/units/convert?from=&to=&qty= —— 计重单位两两转换（系统内置换算率派生）
async fn convert(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(q): Query<Convert>,
) -> AppResult<Json<Value>> {
    // 校验登录态（token_version）：改过密码的旧令牌不得再调用
    crate::routes::rbac::check_token_version(&state.db, &auth).await?;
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
use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::error::{AppError, AppResult};
use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(list).post(create))
        .route("/{id}", get(get_one).put(update).delete(remove))
        .route("/{id}/products", get(bound_products).put(set_products))
}

// ---------- 类型 ----------

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct TemplateListRow {
    pub id: i64,
    pub name: String,
    pub remark: String,
    pub attr_count: i64,
    pub bound_count: i64,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    /// 模版名称模糊搜索
    pub q: Option<String>,
    #[serde(flatten)]
    pub page: crate::routes::PageQuery,
}

#[derive(Debug, Deserialize)]
pub struct AttrIn {
    pub name: String,
    /// text / textarea / enum / image / video
    pub attr_type: String,
    #[serde(default)]
    pub is_required: Option<bool>,
    #[serde(default)]
    pub default_value: Option<String>,
    #[serde(default)]
    pub options: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct TemplateInput {
    pub name: String,
    #[serde(default)]
    pub remark: Option<String>,
    #[serde(default)]
    pub attrs: Option<Vec<AttrIn>>,
}

#[derive(Debug, Deserialize)]
pub struct BindInput {
    pub product_ids: Vec<i64>,
}

/// 校验后的属性（sort_order 由数组顺序生成）
struct ValidAttr {
    name: String,
    attr_type: String,
    is_required: bool,
    default_value: Option<String>,
    options: Vec<String>,
}

const ATTR_TYPES: [&str; 5] = ["text", "textarea", "enum", "image", "video"];

/// 校验并归一化属性清单：
/// - 名称非空、≤64 字符、同模版内不重复（库为 ci 排序规则，按小写归一去重）
/// - 候选值非空、≤64 字符、同属性内不重复
/// - enum 至少 1 个候选值；default_value ≤255 字符且 enum 类型必须命中候选值
/// - image/video 不支持默认值（传非空报 400）
fn validate_attrs(attrs: &[AttrIn]) -> AppResult<Vec<ValidAttr>> {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out: Vec<ValidAttr> = Vec::new();
    for a in attrs {
        let name = a.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::BadRequest("属性名不能为空".into()));
        }
        if name.chars().count() > 64 {
            return Err(AppError::BadRequest("属性名最长 64 位".into()));
        }
        // 库为 utf8mb4_unicode_ci（大小写不敏感），查重须按小写归一，否则撞 uq_btattr_name 变 500
        if !seen.insert(name.to_lowercase()) {
            return Err(AppError::BadRequest(format!("属性名「{name}」重复")));
        }
        if !ATTR_TYPES.contains(&a.attr_type.as_str()) {
            return Err(AppError::BadRequest(format!(
                "属性类型无效：{}（可选 text/textarea/enum/image/video）",
                a.attr_type
            )));
        }
        let is_required = a.is_required.unwrap_or(false);

        // 候选值归一：去空、去重（ci 口径同属性名）
        let mut opts: Vec<String> = Vec::new();
        let mut opt_seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for raw in a.options.as_deref().unwrap_or(&[]) {
            let v = raw.trim().to_string();
            if v.is_empty() {
                return Err(AppError::BadRequest("枚举候选值不能为空".into()));
            }
            if v.chars().count() > 64 {
                return Err(AppError::BadRequest("枚举候选值最长 64 位".into()));
            }
            if !opt_seen.insert(v.to_lowercase()) {
                return Err(AppError::BadRequest(format!("候选值「{v}」重复")));
            }
            opts.push(v);
        }
        if a.attr_type == "enum" && opts.is_empty() {
            return Err(AppError::BadRequest(format!(
                "枚举属性「{name}」至少需要一个候选值"
            )));
        }

        let default_value = a.default_value.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if let Some(dv) = default_value {
            if dv.chars().count() > 255 {
                return Err(AppError::BadRequest("默认值最长 255 位".into()));
            }
            if a.attr_type == "image" || a.attr_type == "video" {
                return Err(AppError::BadRequest(format!(
                    "属性「{name}」为图片/视频类型，不支持默认值"
                )));
            }
            if a.attr_type == "enum" && !opts.iter().any(|o| o == dv) {
                return Err(AppError::BadRequest(format!(
                    "属性「{name}」的默认值必须是候选值之一"
                )));
            }
        }

        out.push(ValidAttr {
            name,
            attr_type: a.attr_type.clone(),
            is_required,
            default_value: default_value.map(str::to_string),
            options: opts,
        });
    }
    Ok(out)
}

/// 校验模版基本信息，返回 (name, remark)
fn validate_template(input: &TemplateInput) -> AppResult<(String, String)> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("模版名称不能为空".into()));
    }
    if name.chars().count() > 64 {
        return Err(AppError::BadRequest("模版名称最长 64 位".into()));
    }
    let remark = input.remark.as_deref().unwrap_or("").trim().to_string();
    if remark.chars().count() > 255 {
        return Err(AppError::BadRequest("备注最长 255 位".into()));
    }
    Ok((name, remark))
}

/// 写入属性与候选值（sort_order = 数组下标）；唯一键冲突兜底为 400
async fn insert_attrs(
    tx: &mut sqlx::Transaction<'_, sqlx::mysql::MySql>,
    template_id: i64,
    attrs: &[ValidAttr],
) -> AppResult<()> {
    for (i, a) in attrs.iter().enumerate() {
        let res = sqlx::query(
            "INSERT INTO batch_template_attrs (template_id, name, attr_type, is_required, default_value, sort_order)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(template_id)
        .bind(&a.name)
        .bind(&a.attr_type)
        .bind(a.is_required)
        .bind(a.default_value.as_deref())
        .bind(i as i64)
        .execute(&mut **tx)
        .await;
        let attr_id = match res {
            Ok(r) => r.last_insert_id() as i64,
            Err(e) if crate::routes::is_duplicate_key(&e) => {
                return Err(AppError::BadRequest(format!("属性名「{}」重复", a.name)))
            }
            Err(e) => return Err(e.into()),
        };
        for (j, v) in a.options.iter().enumerate() {
            let res = sqlx::query(
                "INSERT INTO batch_template_attr_options (attr_id, option_value, sort_order) VALUES (?, ?, ?)",
            )
            .bind(attr_id)
            .bind(v)
            .bind(j as i64)
            .execute(&mut **tx)
            .await;
            if let Err(e) = res {
                if crate::routes::is_duplicate_key(&e) {
                    return Err(AppError::BadRequest(format!("候选值「{v}」重复")));
                }
                return Err(e.into());
            }
        }
    }
    Ok(())
}

// ---------- 接口 ----------

/// 由 (是否超管, 权限集合) 派生批次模版数据范围：all / own / none（与 units 同口径）
fn bt_scope(is_admin: bool, perms: &[String]) -> &'static str {
    if is_admin || perms.iter().any(|c| c == "data:batch_template:all") {
        "all"
    } else if perms.iter().any(|c| c == "data:batch_template:own") {
        "own"
    } else {
        "none"
    }
}

/// 数据范围校验：当前用户不可见该模版时返回 404（不泄漏存在性，与列表"看不到"语义一致）。
/// scope=none 或 scope=own 且 created_by≠当前用户 → 404「模版不存在」。
async fn ensure_visible(
    db: &sqlx::mysql::MySqlPool,
    auth: &AuthUser,
    scope: &str,
    template_id: i64,
) -> AppResult<()> {
    let (created_by,): (String,) =
        sqlx::query_as("SELECT created_by FROM batch_templates WHERE id = ?")
            .bind(template_id)
            .fetch_optional(db)
            .await?
            .ok_or_else(|| AppError::NotFound("模版不存在".into()))?;
    if scope == "none" || (scope == "own" && created_by != auth.username) {
        return Err(AppError::NotFound("模版不存在".into()));
    }
    Ok(())
}

/// GET /api/batch-templates —— 模版列表（名称模糊搜索；page/page_size 可选分页）
async fn list(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(f): Query<ListQuery>,
) -> AppResult<Json<Value>> {
    let (is_admin, perms) =
        crate::routes::rbac::require_perm_with(&auth, &state.db, "menu:batch_template").await?;
    // 数据权限：all=全部 / own=仅本人创建 / none=不可见（与 units 同口径）
    let scope = bt_scope(is_admin, &perms);
    if scope == "none" {
        return Ok(Json(json!([])));
    }
    let mut clauses: Vec<&str> = Vec::new();
    let mut binds: Vec<String> = Vec::new();
    // q 先 trim 再判空（与 units type / products q 同口径）：纯空格视为不过滤
    if let Some(q) = f.q.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        clauses.push("t.name LIKE ? ESCAPE '\\\\'");
        binds.push(format!("%{}%", crate::routes::escape_like(q)));
    }
    if scope == "own" {
        clauses.push("t.created_by = ?");
        binds.push(auth.username.clone());
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let base_sql = format!(
        "SELECT t.id, t.name, t.remark,
                (SELECT COUNT(*) FROM batch_template_attrs a WHERE a.template_id = t.id) AS attr_count,
                (SELECT COUNT(*) FROM batch_product_templates b WHERE b.template_id = t.id) AS bound_count,
                t.created_by, t.updated_by,
                DATE_FORMAT(t.created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
                DATE_FORMAT(t.updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
         FROM batch_templates t {where_sql}"
    );
    // 分页：传 page_size 时返回 {items,total,page,page_size}
    if let Some((page, page_size)) = f.page.resolve()? {
        let count_sql = format!("SELECT COUNT(*) FROM ({base_sql}) AS x");
        let mut cq = sqlx::query_as::<_, (i64,)>(&count_sql);
        for b in &binds {
            cq = cq.bind(b);
        }
        let (total,): (i64,) = cq.fetch_one(&state.db).await?;
        let page_sql = format!("{base_sql} ORDER BY t.id LIMIT ? OFFSET ?");
        let mut q = sqlx::query_as::<_, TemplateListRow>(&page_sql);
        for b in &binds {
            q = q.bind(b);
        }
        q = q.bind(page_size).bind((page - 1) * page_size);
        let items = q.fetch_all(&state.db).await?;
        return Ok(Json(json!({ "items": items, "total": total, "page": page, "page_size": page_size })));
    }
    let all_sql = format!("{base_sql} ORDER BY t.id");
    let mut q = sqlx::query_as::<_, TemplateListRow>(&all_sql);
    for b in &binds {
        q = q.bind(b);
    }
    let rows = q.fetch_all(&state.db).await?;
    Ok(Json(json!(rows)))
}

/// POST /api/batch-templates —— 新建模版（名称 + 属性清单 + 候选值，单事务）
async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<TemplateInput>,
) -> AppResult<Json<Value>> {
    crate::routes::rbac::require_perm(&auth, &state.db, "btn:batch_template:create").await?;
    let (name, remark) = validate_template(&p)?;
    let attrs = validate_attrs(p.attrs.as_deref().unwrap_or(&[]))?;

    let mut tx = state.db.begin().await?;
    // 先查后插（与 units/categories 同模式）：常规重名走 400，唯一键 1062 仅兜底并发竞态
    let dup: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM batch_templates WHERE name = ? LIMIT 1")
            .bind(&name)
            .fetch_optional(&mut *tx)
            .await?;
    if dup.is_some() {
        return Err(AppError::BadRequest(format!("模版 {name} 已存在")));
    }
    let res = sqlx::query(
        "INSERT INTO batch_templates (name, remark, created_by, updated_by) VALUES (?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(&remark)
    .bind(&auth.username)
    .bind(&auth.username)
    .execute(&mut *tx)
    .await;
    // 并发下 name 唯一键冲突兜底为 400（先查后插的竞态窗口；ci 排序规则天然覆盖大小写变体）
    let template_id = match res {
        Ok(r) => r.last_insert_id() as i64,
        Err(e) if crate::routes::is_duplicate_key(&e) => {
            return Err(AppError::BadRequest(format!("模版 {name} 已存在")))
        }
        Err(e) => return Err(e.into()),
    };
    insert_attrs(&mut tx, template_id, &attrs).await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": template_id })))
}

/// GET /api/batch-templates/{id} —— 详情：基本信息 + 属性（含候选值）+ 已绑定商品
async fn get_one(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let (is_admin, perms) =
        crate::routes::rbac::require_perm_with(&auth, &state.db, "menu:batch_template").await?;
    // 数据范围：own/none 范围访问他人模版一律 404（H1 越权修复）；admin 恒可见
    ensure_visible(&state.db, &auth, bt_scope(is_admin, &perms), id).await?;
    let tpl: Option<(String, String, String, String, Option<String>, Option<String>)> =
        sqlx::query_as(
            "SELECT name, remark, created_by, updated_by,
                    DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s'),
                    DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s')
             FROM batch_templates WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let Some((name, remark, created_by, updated_by, created_at, updated_at)) = tpl else {
        return Err(AppError::NotFound("模版不存在".into()));
    };

    let attr_rows: Vec<(i64, String, String, bool, Option<String>, i64)> = sqlx::query_as(
        "SELECT id, name, attr_type, is_required, default_value, sort_order
         FROM batch_template_attrs WHERE template_id = ? ORDER BY sort_order, id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let mut attrs: Vec<Value> = Vec::new();
    for (attr_id, aname, attr_type, is_required, default_value, sort_order) in attr_rows {
        let opts: Vec<(String, i64)> = sqlx::query_as(
            "SELECT option_value, sort_order FROM batch_template_attr_options
             WHERE attr_id = ? ORDER BY sort_order, id",
        )
        .bind(attr_id)
        .fetch_all(&state.db)
        .await?;
        attrs.push(json!({
            "id": attr_id, "name": aname, "attr_type": attr_type,
            "is_required": is_required, "default_value": default_value, "sort_order": sort_order,
            "options": opts.into_iter().map(|(v, _)| v).collect::<Vec<_>>(),
        }));
    }

    let bound: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT b.product_id, p.name, p.code FROM batch_product_templates b
         JOIN products p ON p.id = b.product_id WHERE b.template_id = ? ORDER BY b.id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(json!({
        "id": id, "name": name, "remark": remark,
        "created_by": created_by, "updated_by": updated_by,
        "created_at": created_at, "updated_at": updated_at,
        "attrs": attrs,
        "bound_products": bound.into_iter().map(|(pid, pname, pcode)| json!({
            "product_id": pid, "name": pname, "code": pcode,
        })).collect::<Vec<_>>(),
    })))
}

/// PUT /api/batch-templates/{id} —— 整体保存：基本信息 + 属性全量替换（事务 + 锁模版自身行）
async fn update(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<TemplateInput>,
) -> AppResult<Json<Value>> {
    let (is_admin, perms) =
        crate::routes::rbac::require_perm_with(&auth, &state.db, "btn:batch_template:update").await?;
    let (name, remark) = validate_template(&p)?;
    let attrs = validate_attrs(p.attrs.as_deref().unwrap_or(&[]))?;

    let mut tx = state.db.begin().await?;
    // 锁模版自身行：与并发更新/删除/绑定串行化，防止全量替换交错
    let locked: Option<(String,)> =
        sqlx::query_as("SELECT created_by FROM batch_templates WHERE id = ? FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(locked) = locked else {
        return Err(AppError::NotFound("模版不存在".into()));
    };
    // 数据范围：own/none 范围不允许改他人模版（404，不泄漏存在性）
    let scope = bt_scope(is_admin, &perms);
    if scope == "none" || (scope == "own" && locked.0 != auth.username) {
        return Err(AppError::NotFound("模版不存在".into()));
    }
    // 改名查重（ci 排序规则下 = 大小写不敏感）
    let dup: Option<(i64,)> = sqlx::query_as("SELECT id FROM batch_templates WHERE name = ? AND id <> ? LIMIT 1")
        .bind(&name)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    if dup.is_some() {
        return Err(AppError::BadRequest(format!("模版 {name} 已存在")));
    }
    let res = sqlx::query("UPDATE batch_templates SET name = ?, remark = ?, updated_by = ? WHERE id = ?")
        .bind(&name)
        .bind(&remark)
        .bind(&auth.username)
        .bind(id)
        .execute(&mut *tx)
        .await;
    if let Err(e) = res {
        if crate::routes::is_duplicate_key(&e) {
            return Err(AppError::BadRequest(format!("模版 {name} 已存在")));
        }
        return Err(e.into());
    }
    // 属性全量替换：删除触发候选值级联，再按入参顺序重写
    sqlx::query("DELETE FROM batch_template_attrs WHERE template_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    insert_attrs(&mut tx, id, &attrs).await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id })))
}

/// DELETE /api/batch-templates/{id} —— 删除保护：已绑定商品时禁止删除，须先解除绑定
async fn remove(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    let (is_admin, perms) =
        crate::routes::rbac::require_perm_with(&auth, &state.db, "btn:batch_template:delete").await?;
    let mut tx = state.db.begin().await?;
    // 锁模版自身行：与绑定操作串行化，防止"检查通过→并发绑定→删除"窗口
    let locked: Option<(String,)> =
        sqlx::query_as("SELECT created_by FROM batch_templates WHERE id = ? FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(locked) = locked else {
        return Err(AppError::NotFound("模版不存在".into()));
    };
    // 数据范围：own/none 范围不允许删他人模版（404，不泄漏存在性）
    let scope = bt_scope(is_admin, &perms);
    if scope == "none" || (scope == "own" && locked.0 != auth.username) {
        return Err(AppError::NotFound("模版不存在".into()));
    }
    let bound: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM batch_product_templates WHERE template_id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if bound.0 > 0 {
        return Err(AppError::BadRequest(format!(
            "该模版已绑定 {} 个商品，请先解除绑定",
            bound.0
        )));
    }
    sqlx::query("DELETE FROM batch_templates WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

/// GET /api/batch-templates/{id}/products —— 绑定弹窗商品候选列表（q + 分页，标记 bound_template_id）
async fn bound_products(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(f): Query<ListQuery>,
) -> AppResult<Json<Value>> {
    let (is_admin, perms) =
        crate::routes::rbac::require_perm_with(&auth, &state.db, "menu:batch_template").await?;
    // 数据范围：own/none 范围访问他人模版一律 404（H1 越权修复）；admin 恒可见
    ensure_visible(&state.db, &auth, bt_scope(is_admin, &perms), id).await?;
    let exists: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM batch_templates WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    if exists.is_none() {
        return Err(AppError::NotFound("模版不存在".into()));
    }
    let mut clauses: Vec<&str> = Vec::new();
    let mut binds: Vec<String> = Vec::new();
    if let Some(q) = f.q.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        // 与 products 列表同口径：名称 / 编码 / 规格 模糊；搜索词转义 LIKE 通配符
        clauses.push("(p.name LIKE ? ESCAPE '\\\\' OR p.code LIKE ? ESCAPE '\\\\' OR p.spec LIKE ? ESCAPE '\\\\')");
        let like = format!("%{}%", crate::routes::escape_like(q));
        binds.push(like.clone());
        binds.push(like.clone());
        binds.push(like);
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let base_sql = format!(
        "SELECT p.id, p.code, p.name, p.unit, p.spec, b.template_id AS bound_template_id
         FROM products p LEFT JOIN batch_product_templates b ON b.product_id = p.id {where_sql}"
    );
    if let Some((page, page_size)) = f.page.resolve()? {
        let count_sql = format!("SELECT COUNT(*) FROM ({base_sql}) AS x");
        let mut cq = sqlx::query_as::<_, (i64,)>(&count_sql);
        for b in &binds {
            cq = cq.bind(b);
        }
        let (total,): (i64,) = cq.fetch_one(&state.db).await?;
        let page_sql = format!("{base_sql} ORDER BY p.id LIMIT ? OFFSET ?");
        let mut q = sqlx::query_as::<_, BoundProduct>(&page_sql);
        for b in &binds {
            q = q.bind(b);
        }
        q = q.bind(page_size).bind((page - 1) * page_size);
        let items = q.fetch_all(&state.db).await?;
        return Ok(Json(json!({ "items": items, "total": total, "page": page, "page_size": page_size })));
    }
    let all_sql = format!("{base_sql} ORDER BY p.id");
    let mut q = sqlx::query_as::<_, BoundProduct>(&all_sql);
    for b in &binds {
        q = q.bind(b);
    }
    let rows = q.fetch_all(&state.db).await?;
    Ok(Json(json!(rows)))
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct BoundProduct {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub unit: String,
    pub spec: String,
    /// 当前绑定该商品的模版 id（NULL = 未绑定）；前端据此禁用他绑商品的复选框
    pub bound_template_id: Option<i64>,
}

/// PUT /api/batch-templates/{id}/products —— 全量设置绑定：
/// 事务内锁模版行 → 校验商品存在且未被其他模版占用 → 差集 INSERT/DELETE（product_id UNIQUE 兜底并发）
async fn set_products(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<BindInput>,
) -> AppResult<Json<Value>> {
    let (is_admin, perms) =
        crate::routes::rbac::require_perm_with(&auth, &state.db, "btn:batch_template:bind").await?;
    if p.product_ids.iter().any(|x| *x <= 0) {
        return Err(AppError::BadRequest("product_ids 含非法 id".into()));
    }
    // 入参去重（保持顺序，ci 无涉——id 为数值）
    let mut wanted: Vec<i64> = Vec::new();
    let mut seen: std::collections::HashSet<i64> = std::collections::HashSet::new();
    for pid in &p.product_ids {
        if seen.insert(*pid) {
            wanted.push(*pid);
        }
    }

    let mut tx = state.db.begin().await?;
    // 锁模版自身行：与删除保护（锁模版行 COUNT 后删）及并发绑定串行化
    let locked: Option<(String,)> =
        sqlx::query_as("SELECT created_by FROM batch_templates WHERE id = ? FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(locked) = locked else {
        return Err(AppError::NotFound("模版不存在".into()));
    };
    // 数据范围：own/none 范围不允许绑定他人模版（404，不泄漏存在性）
    let scope = bt_scope(is_admin, &perms);
    if scope == "none" || (scope == "own" && locked.0 != auth.username) {
        return Err(AppError::NotFound("模版不存在".into()));
    }

    if !wanted.is_empty() {
        // 占位符串：? , ? , ? ...（数量 = wanted.len()）
        let mut ids_sql = String::new();
        for _ in 0..wanted.len() {
            if !ids_sql.is_empty() {
                ids_sql.push(',');
            }
            ids_sql.push_str("?");
        }
        // 校验商品存在性（按 id 升序锁定，与全库锁序约定一致，防死锁环）
        let prod_sql = format!(
            "SELECT id, name FROM products WHERE id IN ({ids_sql}) ORDER BY id FOR UPDATE"
        );
        let mut q = sqlx::query_as::<_, (i64, String)>(&prod_sql);
        for pid in &wanted {
            q = q.bind(pid);
        }
        let found: Vec<(i64, String)> = q.fetch_all(&mut *tx).await?;
        if found.len() != wanted.len() {
            let found_ids: std::collections::HashSet<i64> = found.iter().map(|(x, _)| *x).collect();
            let missing: Vec<i64> = wanted.iter().copied().filter(|x| !found_ids.contains(x)).collect();
            return Err(AppError::BadRequest(format!(
                "商品不存在（id: {}）",
                missing.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ")
            )));
        }
        // 已被其他模版占用的商品 → 400 指明商品名（product_id UNIQUE 兜底并发窗口）
        let taken_sql = format!(
            "SELECT b.product_id, p.name, t.name, b.template_id
             FROM batch_product_templates b
             JOIN products p ON p.id = b.product_id
             JOIN batch_templates t ON t.id = b.template_id
             WHERE b.product_id IN ({ids_sql})"
        );
        let mut bq = sqlx::query_as::<_, (i64, String, String, i64)>(&taken_sql);
        for pid in &wanted {
            bq = bq.bind(pid);
        }
        let taken: Vec<(i64, String, String, i64)> = bq.fetch_all(&mut *tx).await?;
        for (_pid, pname, tname, tid) in &taken {
            if *tid != id {
                return Err(AppError::BadRequest(format!(
                    "商品「{pname}」已绑定模版「{tname}」，请先解除绑定"
                )));
            }
        }
    }

    // 差集：删除不在目标集合的现有绑定（显式占位符，避免子查询歧义）
    {
        let mut ids_sql = String::new();
        for _ in 0..wanted.len() {
            if !ids_sql.is_empty() {
                ids_sql.push(',');
            }
            ids_sql.push_str("?");
        }
        if wanted.is_empty() {
            sqlx::query("DELETE FROM batch_product_templates WHERE template_id = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        } else {
            let del_sql = format!(
                "DELETE FROM batch_product_templates WHERE template_id = ? AND product_id NOT IN ({ids_sql})"
            );
            let mut dq = sqlx::query(&del_sql).bind(id);
            for pid in &wanted {
                dq = dq.bind(pid);
            }
            dq.execute(&mut *tx).await?;
        }
    }
    // 差集：插入缺失的绑定——已绑定本模版的行先 INSERT IGNORE 跳过（全量保存时入参常含现有绑定，
    // 直接 INSERT 会撞 product_id UNIQUE 误报"已绑定其他模版"）；仍冲突 = 并发窗口被其他模版抢占
    for pid in &wanted {
        let res = sqlx::query("INSERT IGNORE INTO batch_product_templates (template_id, product_id) VALUES (?, ?)")
            .bind(id)
            .bind(pid)
            .execute(&mut *tx)
            .await;
        if let Err(e) = res {
            return Err(e.into());
        }
        // IGNORE 吞掉冲突后检查是否真的插入成功；未插入 = 该商品已被其他模版绑定
        let cnt: (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM batch_product_templates WHERE template_id = ? AND product_id = ?",
        )
        .bind(id)
        .bind(pid)
        .fetch_one(&mut *tx)
        .await?;
        if cnt.0 == 0 {
            let pname: Option<(String,)> = sqlx::query_as("SELECT name FROM products WHERE id = ?")
                .bind(pid)
                .fetch_optional(&state.db)
                .await?;
            return Err(AppError::BadRequest(format!(
                "商品「{}」已绑定其他模版",
                pname.map(|r| r.0).unwrap_or_else(|| pid.to_string())
            )));
        }
    }
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "bound": wanted.len() })))
}
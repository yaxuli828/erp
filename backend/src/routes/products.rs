use axum::extract::{Path, Query, State};
use axum::routing::get;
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
        .route("/{id}", get(get_one).put(update).delete(remove))
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct Product {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub category_id: i64,
    pub category_name: Option<String>,
    pub product_type: String,
    pub unit: String,
    pub spec: String,
    pub brand: String,
    pub barcode: Option<String>,
    pub extra_count: i64,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

const SELECT_ALL: &str = "SELECT p.id, p.code, p.name, p.category_id, c.name AS category_name, p.product_type,
        p.unit, p.spec, p.brand,
        (SELECT pb.barcode FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.is_primary = 1 LIMIT 1) AS barcode,
        (SELECT COUNT(*) FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.is_primary = 0) AS extra_count,
        p.created_by, p.updated_by,
        DATE_FORMAT(p.created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
        DATE_FORMAT(p.updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
    FROM products p LEFT JOIN categories c ON c.id = p.category_id";

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    /// 按分类过滤
    pub category_id: Option<i64>,
    /// 名称 / 条码 / 规格 模糊搜索
    pub q: Option<String>,
    /// 可选分页参数
    #[serde(flatten)]
    pub page: crate::routes::PageQuery,
}

#[derive(Debug, Deserialize)]
pub struct ProductInput {
    pub name: String,
    pub category_id: i64,
    /// weight = 计重商品，count = 计数商品
    pub product_type: String,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub spec: Option<String>,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub barcode: Option<String>,
    /// 附加条码列表
    #[serde(default)]
    pub barcodes: Option<Vec<String>>,
}

/// 条码录入归一化：去空、去重；无主条码时第一条升为主条码
fn normalize_barcodes(
    primary: Option<String>,
    extras: Option<Vec<String>>,
) -> AppResult<Vec<(String, i64)>> {
    let mut out: Vec<(String, i64)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut push = |raw: Option<&String>, is_primary: i64| -> AppResult<()> {
        let b = raw.map(|s| s.trim()).filter(|s| !s.is_empty()).map(str::to_string);
        if let Some(b) = b {
            if !seen.insert(b.clone()) {
                return Err(AppError::BadRequest(format!("条码「{b}」重复")));
            }
            out.push((b, is_primary));
        }
        Ok(())
    };
    push(primary.as_ref(), 1)?;
    if let Some(list) = extras.as_ref() {
        for e in list {
            push(Some(e), 0)?;
        }
    }
    if !out.is_empty() && !out.iter().any(|(_, ip)| *ip == 1) {
        out[0].1 = 1;
    }
    Ok(out)
}

async fn check_barcodes_unique(state: &AppState, list: &[(String, i64)], exclude: i64) -> AppResult<()> {
    for (b, _) in list {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT product_id FROM product_barcodes WHERE barcode = ? AND product_id <> ?")
                .bind(b)
                .bind(exclude)
                .fetch_optional(&state.db)
                .await?;
        if row.is_some() {
            return Err(AppError::BadRequest(format!("条码「{b}」已被其他商品使用")));
        }
    }
    Ok(())
}

/// 条码插入（须在事务连接上执行）；并发下唯一键冲突(1062)映射为 400 友好提示
async fn insert_barcodes(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    product_id: i64,
    list: &[(String, i64)],
) -> AppResult<()> {
    for (b, ip) in list {
        let res = sqlx::query("INSERT INTO product_barcodes (product_id, barcode, is_primary) VALUES (?, ?, ?)")
            .bind(product_id)
            .bind(b)
            .bind(ip)
            .execute(&mut **tx)
            .await;
        if let Err(e) = res {
            if is_duplicate_key(&e) {
                return Err(AppError::BadRequest(format!("条码「{b}」已被其他商品使用")));
            }
            return Err(e.into());
        }
    }
    Ok(())
}

/// 判断是否为 MySQL 唯一键冲突（错误码 1062）——复用 routes::is_duplicate_key
fn is_duplicate_key(e: &sqlx::Error) -> bool {
    crate::routes::is_duplicate_key(e)
}

/// GET /api/products —— 商品列表（分类过滤 + 搜索；page/page_size 可选分页）
async fn list(
    auth: AuthUser,
    State(state): State<AppState>,
    Query(qry): Query<ListQuery>,
) -> AppResult<Json<Value>> {
    require_perm(&auth, &state.db, "menu:maintenance").await?;

    let mut base = format!("{SELECT_ALL} WHERE 1 = 1");
    if qry.category_id.is_some() {
        // 分类过滤含后代：点一级/二级分类时列出其下所有层级挂载的商品
        // （categories 最多三级，递归两层即覆盖全树）
        base.push_str(
            " AND (p.category_id = ? OR p.category_id IN (SELECT c2.id FROM categories c2 WHERE c2.parent_id = ?) OR p.category_id IN (SELECT c3.id FROM categories c3 WHERE c3.parent_id IN (SELECT c2b.id FROM categories c2b WHERE c2b.parent_id = ?)))",
        );
    }
    let qtext = qry
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if qtext.is_some() {
        base.push_str(" AND (p.name LIKE ? OR p.spec LIKE ? OR EXISTS (SELECT 1 FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.barcode LIKE ?))");
    }

    // 给查询按过滤器追加绑定参数（count / 列表查询共用）
    macro_rules! bind_filters {
        ($q:expr) => {{
            let mut q = $q;
            if let Some(cid) = qry.category_id {
                // 分类过滤参数绑定 3 次（自身 + 二级子树 + 三级子树）
                q = q.bind(cid).bind(cid).bind(cid);
            }
            if let Some(t) = &qtext {
                let like = format!("%{t}%");
                q = q.bind(like.clone()).bind(like.clone()).bind(like);
            }
            q
        }};
    }

    // 分页：传 page_size 时返回 {items,total,page,page_size}
    if let Some((page, page_size)) = qry.page.resolve()? {
        let count_sql = format!("SELECT COUNT(*) FROM ({base}) AS t");
        let (total,): (i64,) = bind_filters!(sqlx::query_as::<_, (i64,)>(&count_sql))
            .fetch_one(&state.db)
            .await?;
        let page_sql = format!("{base} ORDER BY p.id LIMIT ? OFFSET ?");
        let items = bind_filters!(sqlx::query_as::<_, Product>(&page_sql))
            .bind(page_size)
            .bind((page - 1) * page_size)
            .fetch_all(&state.db)
            .await?;
        return Ok(Json(json!({ "items": items, "total": total, "page": page, "page_size": page_size })));
    }
    let all_sql = format!("{base} ORDER BY p.id");
    let rows = bind_filters!(sqlx::query_as::<_, Product>(&all_sql))
        .fetch_all(&state.db)
        .await?;
    Ok(Json(json!(rows)))
}

/// POST /api/products —— 新增商品（计重 / 计数按权限点分别校验）
async fn create(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(p): Json<ProductInput>,
) -> AppResult<Json<Product>> {
    let ty = match p.product_type.as_str() {
        "weight" => {
            require_perm(&auth, &state.db, "btn:maintenance:create_weight").await?;
            "weight"
        }
        "count" => {
            require_perm(&auth, &state.db, "btn:maintenance:create_count").await?;
            "count"
        }
        _ => return Err(AppError::BadRequest("product_type 必须为 weight 或 count".into())),
    };

    let name = p.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("商品名称不能为空".into()));
    }

    let unit = p
        .unit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    if unit.is_empty() {
        return Err(AppError::BadRequest("基本单位不能为空".into()));
    }

    let spec = p.spec.as_deref().map(str::trim).unwrap_or("").to_string();
    let brand = p.brand.as_deref().map(str::trim).unwrap_or("").to_string();

    let bc_list = normalize_barcodes(p.barcode.clone(), p.barcodes.clone())?;
    check_barcodes_unique(&state, &bc_list, 0).await?;

    // 商品编码：SP + 10 位序号，经 product_code_seq 行锁原子取号（避免并发下 MAX+1 重复）
    let mut conn = state.db.acquire().await?;
    sqlx::query("UPDATE product_code_seq SET n = LAST_INSERT_ID(n + 1) WHERE id = 1")
        .execute(&mut *conn)
        .await?;
    let (n,): (i64,) = sqlx::query_as("SELECT CAST(LAST_INSERT_ID() AS SIGNED)")
        .fetch_one(&mut *conn)
        .await?;
    drop(conn);
    let code = format!("SP{:010}", n);

    let id = {
        // 商品与条码在同一事务写入，避免半截数据；条码唯一键冲突映射为 400。
        // 分类/单位存在性检查与写入同事务且被引用行 FOR UPDATE：
        // 与"删除分类、单位改名/删除"（均锁被引用行）串行化，
        // 防止检查通过后被引用对象被并发修改/删除产生悬空引用
        let mut tx = state.db.begin().await?;
        let cat: Option<(i64,)> = sqlx::query_as("SELECT id FROM categories WHERE id = ? AND level = 3 FOR UPDATE")
            .bind(p.category_id)
            .fetch_optional(&mut *tx)
            .await?;
        if cat.is_none() {
            // 业务规则：商品只能挂三级分类；非三级返回 400 明确提示（不存在仍 404 语义由 400 覆盖可接受）
            let exists: Option<(i64,)> = sqlx::query_as("SELECT level FROM categories WHERE id = ?")
                .bind(p.category_id)
                .fetch_optional(&mut *tx)
                .await?;
            return Err(match exists {
                None => AppError::NotFound("分类不存在".into()),
                Some(_) => AppError::BadRequest("商品只能挂在三级分类下".into()),
            });
        }
        let dup: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM products WHERE name = ? AND category_id = ?")
                .bind(&name)
                .bind(p.category_id)
                .fetch_optional(&mut *tx)
                .await?;
        if dup.is_some() {
            return Err(AppError::BadRequest(format!(
                "该分类下已存在同名商品「{name}」"
            )));
        }
        let u: Option<(String,)> = sqlx::query_as("SELECT unit_type FROM units WHERE name = ? FOR UPDATE")
            .bind(&unit)
            .fetch_optional(&mut *tx)
            .await?;
        let (ut,) = u.ok_or_else(|| {
            AppError::BadRequest(format!("单位「{unit}」不存在，请先在单位维护中添加"))
        })?;
        if ut != ty {
            return Err(AppError::BadRequest(format!(
                "单位「{unit}」与商品类型不匹配"
            )));
        }
        let res = sqlx::query(
            "INSERT INTO products (code, name, category_id, product_type, unit, spec, brand, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&code)
        .bind(&name)
        .bind(p.category_id)
        .bind(ty)
        .bind(&unit)
        .bind(&spec)
        .bind(&brand)
        .bind(&auth.username)
        .bind(&auth.username)
        .execute(&mut *tx)
        .await;
        // 同分类同名唯一键兜底：并发下先查后插竞态时映射为 400
        let id = match res {
            Ok(r) => r.last_insert_id() as i64,
            Err(e) if is_duplicate_key(&e) => {
                return Err(AppError::BadRequest(format!(
                    "该分类下已存在同名商品「{name}」"
                )));
            }
            Err(e) => return Err(e.into()),
        };
        insert_barcodes(&mut tx, id, &bc_list).await?;
        tx.commit().await?;
        id
    };

    let row = sqlx::query_as::<_, Product>(&format!("{SELECT_ALL} WHERE p.id = ?"))
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(row))
}

#[derive(Debug, Serialize)]
pub struct ProductDetail {
    #[serde(flatten)]
    pub product: Product,
    /// 全部条码（主条码在前）
    pub barcodes: Vec<String>,
}

/// GET /api/products/{id} —— 单个商品（编辑弹窗加载，含全部条码）
async fn get_one(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<Json<ProductDetail>> {
    require_perm(&auth, &state.db, "menu:maintenance").await?;
    let row = sqlx::query_as::<_, Product>(&format!("{SELECT_ALL} WHERE p.id = ?"))
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let product = row.ok_or_else(|| AppError::NotFound("商品不存在".into()))?;
    let barcode_rows = sqlx::query_as::<_, (String,)>(
        "SELECT barcode FROM product_barcodes WHERE product_id = ? ORDER BY is_primary DESC, id",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    let barcodes: Vec<String> = barcode_rows.into_iter().map(|(b,)| b).collect();
    Ok(Json(ProductDetail { product, barcodes }))
}

/// PUT /api/products/{id} —— 编辑商品（类型不可改，单位按现有类型校验）
async fn update(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(p): Json<ProductInput>,
) -> AppResult<Json<Product>> {
    require_perm(&auth, &state.db, "btn:maintenance:update").await?;
    let cur: Option<(String,)> =
        sqlx::query_as("SELECT product_type FROM products WHERE id = ?")
            .bind(id)
            .fetch_optional(&state.db)
        .await?;
    let (ty,) = cur.ok_or_else(|| AppError::NotFound("商品不存在".into()))?;

    let name = p.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("商品名称不能为空".into()));
    }

    let unit = p
        .unit
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    if unit.is_empty() {
        return Err(AppError::BadRequest("基本单位不能为空".into()));
    }

    let spec = p.spec.as_deref().map(str::trim).unwrap_or("").to_string();
    let brand = p.brand.as_deref().map(str::trim).unwrap_or("").to_string();

    let bc_list = normalize_barcodes(p.barcode.clone(), p.barcodes.clone())?;
    check_barcodes_unique(&state, &bc_list, id).await?;
    // 商品更新与条码重写在同一事务，避免半截数据；条码唯一键冲突映射为 400。
    // 分类/单位存在性检查与写入同事务且被引用行 FOR UPDATE：
    // 与"删除分类、单位改名/删除"（均锁被引用行）串行化，防止悬空引用
    {
        let mut tx = state.db.begin().await?;
        // 锁序须与"删除分类/单位改名删除"一致：分类→单位→商品自身行。
        // 若先锁商品自身行，则当商品仍属被删分类/被改名单位时，
        // 与 T2 的「锁 C/U → 扫描 products」形成锁序反转死锁环
        let cat: Option<(i64,)> = sqlx::query_as("SELECT id FROM categories WHERE id = ? AND level = 3 FOR UPDATE")
            .bind(p.category_id)
            .fetch_optional(&mut *tx)
            .await?;
        if cat.is_none() {
            let exists: Option<(i64,)> = sqlx::query_as("SELECT level FROM categories WHERE id = ?")
                .bind(p.category_id)
                .fetch_optional(&mut *tx)
                .await?;
            return Err(match exists {
                None => AppError::NotFound("分类不存在".into()),
                Some(_) => AppError::BadRequest("商品只能挂在三级分类下".into()),
            });
        }
        let dup: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM products WHERE name = ? AND category_id = ? AND id <> ?",
        )
        .bind(&name)
        .bind(p.category_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if dup.is_some() {
            return Err(AppError::BadRequest(format!(
                "该分类下已存在同名商品「{name}」"
            )));
        }
        let u: Option<(String,)> = sqlx::query_as("SELECT unit_type FROM units WHERE name = ? FOR UPDATE")
            .bind(&unit)
            .fetch_optional(&mut *tx)
            .await?;
        let (ut,) = u.ok_or_else(|| {
            AppError::BadRequest(format!("单位「{unit}」不存在，请先在单位维护中添加"))
        })?;
        if ut != ty {
            return Err(AppError::BadRequest(format!(
                "单位「{unit}」与商品类型不匹配"
            )));
        }
        // 锁商品自身行：并发编辑同一商品时串行化，避免条码「全删重插」交错
        // 产生多条 is_primary=1（(product_id,is_primary) 无唯一约束，列表子查询任取其一）；
        // 兼作并发删除兜底（影响 0 行/查无 → 404）
        let self_row: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE id = ? FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        if self_row.is_none() {
            return Err(AppError::NotFound("商品不存在".into()));
        }
        let res = sqlx::query(
            "UPDATE products SET name = ?, category_id = ?, unit = ?, spec = ?, brand = ?, updated_by = ? WHERE id = ?",
        )
        .bind(&name)
        .bind(p.category_id)
        .bind(&unit)
        .bind(&spec)
        .bind(&brand)
        .bind(&auth.username)
        .bind(id)
        .execute(&mut *tx)
        .await;
        // 同分类同名唯一键兜底：并发下先查后改竞态时映射为 400
        if let Err(e) = res {
            if is_duplicate_key(&e) {
                return Err(AppError::BadRequest(format!(
                    "该分类下已存在同名商品「{name}」"
                )));
            }
            return Err(e.into());
        }
        sqlx::query("DELETE FROM product_barcodes WHERE product_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        insert_barcodes(&mut tx, id, &bc_list).await?;
        tx.commit().await?;
    }

    let row = sqlx::query_as::<_, Product>(&format!("{SELECT_ALL} WHERE p.id = ?"))
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    Ok(Json(row))
}

/// DELETE /api/products/{id} —— 删除商品（连同条码）
async fn remove(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    require_perm(&auth, &state.db, "btn:maintenance:delete").await?;
    let row: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if row.is_none() {
        return Err(AppError::NotFound("商品不存在".into()));
    }
    sqlx::query("DELETE FROM product_barcodes WHERE product_id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM products WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

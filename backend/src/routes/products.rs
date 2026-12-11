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
    /// 是否开启多单位
    pub multi_unit: bool,
    /// 多单位转换链级数（0 = 未开启或未配置）
    pub units_count: i64,
    pub barcode: Option<String>,
    pub extra_count: i64,
    pub created_by: String,
    pub updated_by: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

const SELECT_ALL: &str = "SELECT p.id, p.code, p.name, p.category_id, c.name AS category_name, p.product_type,
        p.unit, p.spec, p.brand, p.multi_unit,
        (SELECT COUNT(*) FROM product_units pu WHERE pu.product_id = p.id) AS units_count,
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
    /// 是否开启多单位（缺省 false）
    #[serde(default)]
    pub multi_unit: Option<bool>,
    /// 多单位转换链（仅 multi_unit=true 时有效；首级源单位固定为基本单位，
    /// 后续级源单位为上一级目标单位，故入参只需给目标单位与数值）
    #[serde(default)]
    pub units: Option<Vec<UnitInput>>,
}

/// 多单位转换链单级入参：源单位由链上位置决定（首级=基本单位，后续=上一级目标）
#[derive(Debug, Deserialize)]
pub struct UnitInput {
    /// 目标单位名（须在单位维护中存在）
    pub to_unit: String,
    /// 数量倍数：1 个 to_unit = qty 个 from_unit（计重首级无意义，忽略）
    #[serde(default)]
    pub qty: Option<f64>,
    /// 毛重（仅计重商品首级）
    #[serde(default)]
    pub gross_weight: Option<f64>,
    /// 皮重（仅计重商品首级）
    #[serde(default)]
    pub tare_weight: Option<f64>,
}

/// 归一化后的转换链单级（落库用）
#[derive(Debug)]
struct UnitChainRow {
    sort_order: i64,
    from_unit: String,
    to_unit: String,
    qty: f64,
    gross_weight: Option<f64>,
    tare_weight: Option<f64>,
    net_weight: Option<f64>,
}

/// 校验并归一化多单位转换链（须在事务内调用；被引用单位行 FOR UPDATE，
/// 与"单位改名/删除"串行化，防止悬空引用）。
/// 规则：首级源单位固定为基本单位、后续级源单位为上一级目标；整条链单位不得重复；
/// 计重商品首级 计重→计数（毛重/皮重 > 0 且毛重 > 皮重，净重自动算），后续级 计数→计数（qty > 0）；
/// 计数商品各级 计数→计数（qty > 0）；不允许 计重→计重（units 内置 base_rate，/api/units/convert 已覆盖）。
async fn validate_unit_chain(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    product_type: &str,
    base_unit: &str,
    units: &[UnitInput],
) -> AppResult<Vec<UnitChainRow>> {
    if units.is_empty() {
        return Err(AppError::BadRequest("请至少配置一级多单位转换".into()));
    }
    // 先收集整条链涉及的全部单位（基本单位 + 各级目标单位），去重后按名称排序统一加锁。
    // 锁序确定性是防死锁环的关键：两条单位顺序相反的链（甲→乙→丙 与 丙→乙→甲）若按链序
    // 逐个加锁会形成"持乙等丙 / 持丙等乙"的环；统一排序后任意事务对同一单位集合的加锁
    // 顺序一致，与 units 改名/删除（锁单位行）及其他商品链均不会互等。
    let mut all_units: Vec<String> = vec![base_unit.to_string()];
    for u in units {
        let to = u.to_unit.trim().to_string();
        if !all_units.contains(&to) {
            all_units.push(to);
        }
    }
    all_units.sort();
    let mut locked_types: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for name in &all_units {
        let row: Option<(String,)> =
            sqlx::query_as("SELECT unit_type FROM units WHERE name = ? FOR UPDATE")
                .bind(name)
                .fetch_optional(&mut **tx)
                .await?;
        let (unit_type,) = row.ok_or_else(|| {
            AppError::BadRequest(format!("单位「{name}」不存在，请先在单位维护中添加"))
        })?;
        locked_types.insert(name.clone(), unit_type);
    }
    let mut out: Vec<UnitChainRow> = Vec::new();
    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();
    used.insert(base_unit.to_string());
    let mut prev_to = base_unit.to_string();
    for (i, u) in units.iter().enumerate() {
        let to = u.to_unit.trim();
        if to.is_empty() {
            return Err(AppError::BadRequest(format!(
                "第 {} 级转换的目标单位不能为空",
                i + 1
            )));
        }
        if !used.insert(to.to_string()) {
            return Err(AppError::BadRequest(format!(
                "转换链中单位「{to}」重复"
            )));
        }
        // 源/目标单位已在上方排序锁阶段统一加锁并校验存在，这里直接读锁内快照的类型
        let from_type = locked_types
            .get(prev_to.as_str())
            .ok_or_else(|| AppError::BadRequest("转换链单位状态异常".into()))?
            .clone();
        let to_type = locked_types
            .get(to)
            .ok_or_else(|| AppError::BadRequest("转换链单位状态异常".into()))?
            .clone();

        let (qty, gross, tare, net) = if product_type == "weight" && i == 0 {
            // 计重商品首级：计重→计数，输入毛重/皮重，净重自动算
            if from_type != "weight" {
                return Err(AppError::BadRequest(
                    "计重商品的基本单位须为计重单位".into(),
                ));
            }
            if to_type == "weight" {
                return Err(AppError::BadRequest(
                    "计重单位之间已有内置换算比例，无需建立计重到计重的转换".into(),
                ));
            }
            let gross = u.gross_weight.unwrap_or(0.0);
            let tare = u.tare_weight.unwrap_or(0.0);
            if !(gross > 0.0) {
                return Err(AppError::BadRequest("毛重须大于 0".into()));
            }
            // is_finite 防御性钉住：serde_json 对越界 JSON 字面量已 422，
            // 此处与 Node（JSON.parse 产出 Infinity）同口径拦截无穷值
            if !gross.is_finite() {
                return Err(AppError::BadRequest("毛重须为有限数值".into()));
            }
            // 皮重可留空（缺省 0，净重即毛重）；填了则须为不小于 0 的数值
            if !(tare >= 0.0) {
                return Err(AppError::BadRequest("皮重须为不小于 0 的数值".into()));
            }
            if !tare.is_finite() {
                return Err(AppError::BadRequest("皮重须为有限数值".into()));
            }
            if !(gross > tare) {
                return Err(AppError::BadRequest("毛重须大于皮重".into()));
            }
            (0.0, Some(gross), Some(tare), Some(gross - tare))
        } else {
            // 其余级（及计数商品全部级）：计数→计数 的数量倍数
            if to_type == "weight" {
                return Err(AppError::BadRequest(
                    "计数类转换只能使用计数单位".into(),
                ));
            }
            if from_type != "count" || to_type != "count" {
                return Err(AppError::BadRequest(format!(
                    "第 {} 级转换须为计数单位之间的转换",
                    i + 1
                )));
            }
            let qty = u.qty.unwrap_or(0.0);
            if !(qty > 0.0) {
                return Err(AppError::BadRequest(format!(
                    "第 {} 级转换的数量倍数须大于 0",
                    i + 1
                )));
            }
            // is_finite 防御性钉住（同毛重/皮重：与 Node JSON.parse Infinity 同口径）
            if !qty.is_finite() {
                return Err(AppError::BadRequest(format!(
                    "第 {} 级转换的数量倍数须为有限数值",
                    i + 1
                )));
            }
            (qty, None, None, None)
        };

        out.push(UnitChainRow {
            sort_order: i as i64,
            from_unit: prev_to.clone(),
            to_unit: to.to_string(),
            qty,
            gross_weight: gross,
            tare_weight: tare,
            net_weight: net,
        });
        prev_to = to.to_string();
    }
    Ok(out)
}

/// 转换链落库行插入（须在事务连接上执行）
async fn insert_unit_chain(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    product_id: i64,
    chain: &[UnitChainRow],
    username: &str,
) -> AppResult<()> {
    for r in chain {
        sqlx::query(
            "INSERT INTO product_units (product_id, sort_order, from_unit, to_unit, qty, gross_weight, tare_weight, net_weight, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(product_id)
        .bind(r.sort_order)
        .bind(&r.from_unit)
        .bind(&r.to_unit)
        .bind(r.qty)
        .bind(r.gross_weight)
        .bind(r.tare_weight)
        .bind(r.net_weight)
        .bind(username)
        .bind(username)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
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
            // 条码列 VARCHAR(64)：超长先 400，避免 MySQL 1406 变 500
            if b.chars().count() > 64 {
                return Err(AppError::BadRequest("条码最长 64 位".into()));
            }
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
        // 搜索词转义 LIKE 通配符：用户输入的 % / _ 按字面匹配
        base.push_str(" AND (p.name LIKE ? ESCAPE '\\\\' OR p.spec LIKE ? ESCAPE '\\\\' OR EXISTS (SELECT 1 FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.barcode LIKE ? ESCAPE '\\\\'))");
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
                let like = format!("%{}%", crate::routes::escape_like(t));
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
    // name/spec/brand 列 VARCHAR(128)：超长先 400（码点口径），避免 MySQL 1406 变 500
    if name.chars().count() > 128 {
        return Err(AppError::BadRequest("商品名称最长 128 位".into()));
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
    if spec.chars().count() > 128 {
        return Err(AppError::BadRequest("规格最长 128 位".into()));
    }
    let brand = p.brand.as_deref().map(str::trim).unwrap_or("").to_string();
    if brand.chars().count() > 128 {
        return Err(AppError::BadRequest("品牌最长 128 位".into()));
    }

    let bc_list = normalize_barcodes(p.barcode.clone(), p.barcodes.clone())?;
    check_barcodes_unique(&state, &bc_list, 0).await?;

    // 商品编码：SP + 10 位序号，经 product_code_seq 行锁原子取号（避免并发下 MAX+1 重复）。
    // 取号在写事务外独立执行（自动提交，行锁随语句即时释放）：避免写事务全程持有 seq 行锁、
    // 拉长并发创建串行窗口（与 Node 镜像 api-server.js 取号模式一致）；
    // 事务失败回滚时序号已耗（LAST_INSERT_ID 不可回退），接受跳号——编码只要求唯一递增
    let code = {
        let mut seq_conn = state.db.acquire().await?;
        sqlx::query("UPDATE product_code_seq SET n = LAST_INSERT_ID(n + 1) WHERE id = 1")
            .execute(&mut *seq_conn)
            .await?;
        let (n,): (i64,) = sqlx::query_as("SELECT CAST(LAST_INSERT_ID() AS SIGNED)")
            .fetch_one(&mut *seq_conn)
            .await?;
        format!("SP{n:010}")
    };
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
        // 多单位转换链：事务内校验归一化（单位行 FOR UPDATE），与商品同事务落库
        let multi = p.multi_unit.unwrap_or(false);
        let chain = if multi {
            validate_unit_chain(&mut tx, ty, &unit, p.units.as_deref().unwrap_or(&[])).await?
        } else {
            Vec::new()
        };
        let res = sqlx::query(
            "INSERT INTO products (code, name, category_id, product_type, unit, spec, brand, multi_unit, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&code)
        .bind(&name)
        .bind(p.category_id)
        .bind(ty)
        .bind(&unit)
        .bind(&spec)
        .bind(&brand)
        .bind(multi)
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
        // 多单位转换链落库（未开启多单位时 chain 为空，不写）
        insert_unit_chain(&mut tx, id, &chain, &auth.username).await?;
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
    /// 多单位转换链（按级序；未开启时为空）
    pub units: Vec<ProductUnitOut>,
}

/// 转换链回包行（详情用）
#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct ProductUnitOut {
    pub sort_order: i64,
    pub from_unit: String,
    pub to_unit: String,
    pub qty: f64,
    pub gross_weight: Option<f64>,
    pub tare_weight: Option<f64>,
    pub net_weight: Option<f64>,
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
    let unit_rows = sqlx::query_as::<_, ProductUnitOut>(
        "SELECT sort_order, from_unit, to_unit, qty, gross_weight, tare_weight, net_weight
         FROM product_units WHERE product_id = ? ORDER BY sort_order",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(ProductDetail { product, barcodes, units: unit_rows }))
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
    // name/spec/brand 列 VARCHAR(128)：超长先 400（码点口径），避免 MySQL 1406 变 500
    if name.chars().count() > 128 {
        return Err(AppError::BadRequest("商品名称最长 128 位".into()));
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
    if spec.chars().count() > 128 {
        return Err(AppError::BadRequest("规格最长 128 位".into()));
    }
    let brand = p.brand.as_deref().map(str::trim).unwrap_or("").to_string();
    if brand.chars().count() > 128 {
        return Err(AppError::BadRequest("品牌最长 128 位".into()));
    }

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
        // 多单位转换链：事务内校验归一化（单位行 FOR UPDATE）。
        // 须在锁商品自身行之前完成，保持「分类→单位→商品」锁序与删除/改名路径一致
        let multi = p.multi_unit.unwrap_or(false);
        let chain = if multi {
            validate_unit_chain(&mut tx, &ty, &unit, p.units.as_deref().unwrap_or(&[])).await?
        } else {
            Vec::new()
        };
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
            "UPDATE products SET name = ?, category_id = ?, unit = ?, spec = ?, brand = ?, multi_unit = ?, updated_by = ? WHERE id = ?",
        )
        .bind(&name)
        .bind(p.category_id)
        .bind(&unit)
        .bind(&spec)
        .bind(&brand)
        .bind(multi)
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
        // 重写多单位转换链：先清旧行再按新链写入（未开启多单位时只清不写）
        sqlx::query("DELETE FROM product_units WHERE product_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        insert_unit_chain(&mut tx, id, &chain, &auth.username).await?;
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
    // 条码与商品在同一事务删除：避免"删条码成功、删商品失败"留下孤儿条码占唯一键
    let mut tx = state.db.begin().await?;
    // 先锁商品自身行再删条码：与 update「商品→条码」锁序一致，避免与并发更新形成
    // 锁序反转死锁环；兼作并发删除兜底（下方 rows_affected 判定）
    let self_row: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE id = ? FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    if self_row.is_none() {
        return Err(AppError::NotFound("商品不存在".into()));
    }
    // product_units.product_id 外键为 ON DELETE CASCADE：商品删除时转换链行随之静默解绑——
    // 预期语义（链随商品消亡，无残留）；条码无外键，须同事务显式删除避免孤儿条码占唯一键
    sqlx::query("DELETE FROM product_barcodes WHERE product_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // rows_affected 判定：持锁后正常必 >0，为 0 说明并发删除竞态，返回 404 而非假 204
    let del = sqlx::query("DELETE FROM products WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if del.rows_affected() == 0 {
        return Err(AppError::NotFound("商品不存在".into()));
    }
    tx.commit().await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

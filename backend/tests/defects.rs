//! 中严重度缺陷回归测试（LIKE 通配符转义 / 密码口径 / 系统单位删除保护）
//! 运行：cargo test（需要本地 MySQL，可用 DATABASE_URL 覆盖）
//! 注：本文件内测试串行执行（--test-threads=1），共享 t_def_* fixture 避免互扰

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use erp_backend::{build_router, AppState};
use serde_json::{json, Value};
use sqlx::mysql::MySqlPool;
use tower::ServiceExt;

async fn pool() -> MySqlPool {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "mysql://root:root@localhost:3306/erp".to_string());
    MySqlPool::connect(&url).await.expect("数据库不可达，无法运行集成测试")
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Value,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let mut req = if body != Value::Null {
        req.header("Content-Type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    } else {
        req.body(Body::empty()).unwrap()
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20).await.unwrap();
    let val: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, val)
}

/// 管理员 token：每个测试使用独立 admin 账号（uname），避免并行互删冲突
async fn admin_token(app: &Router, db: &MySqlPool, uname: &str) -> String {
    let admin_role: (i64,) = sqlx::query_as("SELECT id FROM roles WHERE code = 'admin'")
        .fetch_one(db).await.unwrap();
    sqlx::query("DELETE ur FROM user_roles ur JOIN users u ON u.id = ur.user_id WHERE u.username = ?")
        .bind(uname).execute(db).await.unwrap();
    sqlx::query("DELETE FROM users WHERE username = ?")
        .bind(uname).execute(db).await.unwrap();
    // test123456 的 bcrypt 哈希（与 rbac.rs 一致）
    sqlx::query("INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by) VALUES (?, ?, '缺陷测试管理员', 'admin', 'test', 'test')")
        .bind(uname)
        .bind("$2b$10$c/ViuLe/Hj9sux8VmGnJ9eXeDwAXjFT4UbBqlGgjbKqV0wFZFch9m")
        .execute(db).await.unwrap();
    let (uid,): (i64,) = sqlx::query_as("SELECT id FROM users WHERE username = ?")
        .bind(uname).fetch_one(db).await.unwrap();
    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
        .bind(uid).bind(admin_role.0).execute(db).await.unwrap();

    let (st, v) = call(app, "POST", "/api/auth/login", None,
        json!({"username": uname, "password": "test123456"})).await;
    assert_eq!(st, StatusCode::OK, "管理员登录应成功: {v}");
    v["token"].as_str().unwrap().to_string()
}

/// LIKE 通配符转义：搜索词中的 % 按字面匹配，不作为 SQL 通配符
#[tokio::test]
async fn like_wildcard_literal() {
    let db = pool().await;

    // ---- 清理旧 fixture ----
    sqlx::query("DELETE FROM products WHERE name LIKE 't\\\\_def\\\\_%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM categories WHERE name LIKE 't\\\\_def\\\\_%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM units WHERE name LIKE 't\\\\_def\\\\_%'").execute(&db).await.unwrap();

    // ---- fixture：计数单位 + 三级分类 ----
    sqlx::query("INSERT INTO units (name, unit_type, source, alias, created_by, updated_by) VALUES ('t_def_件', 'count', 'custom', 't_def_件', 'test', 'test')")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_def_分类', 1, NULL, 'test', 'test')")
        .execute(&db).await.unwrap();
    let (c1,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_def_分类'").fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_def_二级', 2, ?, 'test', 'test')")
        .bind(c1).execute(&db).await.unwrap();
    let (c2,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_def_二级'").fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_def_三级', 3, ?, 'test', 'test')")
        .bind(c2).execute(&db).await.unwrap();
    let (c3,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_def_三级'").fetch_one(&db).await.unwrap();

    let app = build_router(AppState { db: db.clone() });
    let token = admin_token(&app, &db, "t_def_admin_like").await;

    // ---- 两个商品：名含 % 与不含（搜索词 Xy9 不会命中种子条码） ----
    for name in ["t_def_Xy9%装", "t_def_Xy9装"] {
        let (st, v) = call(&app, "POST", "/api/products", Some(&token),
            json!({"name": name, "category_id": c3, "product_type": "count", "unit": "t_def_件"})).await;
        assert_eq!(st, StatusCode::OK, "创建商品 {name} 应成功: {v}");
    }

    // ---- 搜「Xy9%」：只命中含 % 的商品（% 为字面量，不是通配符） ----
    let (st, v) = call(&app, "GET", "/api/products?q=Xy9%25", Some(&token), Value::Null).await;
    assert_eq!(st, StatusCode::OK);
    let names: Vec<&str> = v.as_array().unwrap().iter().filter_map(|p| p["name"].as_str()).collect();
    assert_eq!(names, vec!["t_def_Xy9%装"], "搜 Xy9%% 应按字面匹配，只命中含 %% 的商品: {names:?}");

    // ---- 清理 fixture ----
    sqlx::query("DELETE FROM products WHERE name LIKE 't\\\\_def\\\\_%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM categories WHERE name LIKE 't\\\\_def\\\\_%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM units WHERE name LIKE 't\\\\_def\\\\_%'").execute(&db).await.unwrap();
}

/// 密码口径：校验与哈希同用原始串——尾随空格密码创建后可用同串登录、去空格登录失败
#[tokio::test]
async fn password_trailing_space() {
    let db = pool().await;

    // ---- 清理旧 fixture ----
    sqlx::query("DELETE ur FROM user_roles ur JOIN users u ON u.id = ur.user_id WHERE u.username LIKE 't\\\\_pw\\\\_%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM users WHERE username LIKE 't\\\\_pw\\\\_%'").execute(&db).await.unwrap();

    let app = build_router(AppState { db: db.clone() });
    let token = admin_token(&app, &db, "t_def_admin_pw").await;

    // ---- 创建尾随空格密码的用户（原始串 7 字符 ≥6，合法） ----
    let (st, v) = call(&app, "POST", "/api/users", Some(&token),
        json!({"username": "t_pw_space", "password": "secret ", "display_name": "空格密码"})).await;
    assert_eq!(st, StatusCode::OK, "尾随空格密码应可创建: {v}");

    // ---- 同串（含空格）登录成功 ----
    let (st, v) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_pw_space", "password": "secret "})).await;
    assert_eq!(st, StatusCode::OK, "同口径密码应可登录: {v}");

    // ---- 去空格登录失败 ----
    let (st, _) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_pw_space", "password": "secret"})).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "去空格密码不应登录成功");

    // ---- 清理 fixture ----
    sqlx::query("DELETE FROM users WHERE username LIKE 't\\\\_pw\\\\_%'").execute(&db).await.unwrap();
}

/// 系统内置（计重）单位不可删除：403
#[tokio::test]
async fn system_unit_delete_403() {
    let db = pool().await;
    let app = build_router(AppState { db: db.clone() });
    let token = admin_token(&app, &db, "t_def_admin_sys").await;

    // ---- 找一个系统内置单位（source=system，如 kg） ----
    let sys: Option<(i64,)> = sqlx::query_as("SELECT id FROM units WHERE source = 'system' ORDER BY id LIMIT 1")
        .fetch_optional(&db).await.unwrap();
    let Some((id,)) = sys else {
        panic!("测试库应至少有一个系统内置单位");
    };
    let (st, v) = call(&app, "DELETE", &format!("/api/units/{id}"), Some(&token), Value::Null).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "删除系统内置单位应 403: {v}");
}

/// H1 回归：多单位链锁序确定化——两条单位顺序相反的转换链均可创建（排序锁防死锁环），
/// 且链内容落库正确
#[tokio::test]
async fn unit_chain_lock_order() {
    let db = pool().await;

    // ---- 清理旧 fixture ----
    sqlx::query("DELETE FROM product_units WHERE from_unit LIKE 't\\_链%' OR to_unit LIKE 't\\_链%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM products WHERE name LIKE 't\\_链%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM units WHERE name LIKE 't\\_链%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM categories WHERE name LIKE 't\\_链%'").execute(&db).await.unwrap();

    // ---- fixture：三级分类 + 计数单位 链甲/链乙/链丙 ----
    sqlx::query("INSERT INTO units (name, unit_type, source, alias, created_by, updated_by) VALUES ('t_链甲', 'count', 'custom', 't_链甲', 'test', 'test'), ('t_链乙', 'count', 'custom', 't_链乙', 'test', 'test'), ('t_链丙', 'count', 'custom', 't_链丙', 'test', 'test')")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_链分类', 1, NULL, 'test', 'test')")
        .execute(&db).await.unwrap();
    let (c1,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_链分类'").fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_链二级', 2, ?, 'test', 'test')")
        .bind(c1).execute(&db).await.unwrap();
    let (c2,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_链二级'").fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_链三级', 3, ?, 'test', 'test')")
        .bind(c2).execute(&db).await.unwrap();
    let (c3,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_链三级'").fetch_one(&db).await.unwrap();

    let app = build_router(AppState { db: db.clone() });
    let token = admin_token(&app, &db, "t_def_admin_chain").await;

    // ---- 两条单位顺序相反的转换链商品 ----
    let (st, v) = call(&app, "POST", "/api/products", Some(&token),
        json!({"name": "t_链品A", "category_id": c3, "product_type": "count", "unit": "t_链甲",
               "multi_unit": true, "units": [{"to_unit": "t_链乙", "qty": 2}, {"to_unit": "t_链丙", "qty": 3}]})).await;
    assert_eq!(st, StatusCode::OK, "链A 甲→乙→丙 应创建成功: {v}");
    let pa = v["id"].as_i64().unwrap();
    let (st, v) = call(&app, "POST", "/api/products", Some(&token),
        json!({"name": "t_链品B", "category_id": c3, "product_type": "count", "unit": "t_链丙",
               "multi_unit": true, "units": [{"to_unit": "t_链乙", "qty": 2}, {"to_unit": "t_链甲", "qty": 3}]})).await;
    assert_eq!(st, StatusCode::OK, "链B 丙→乙→甲 应创建成功: {v}");
    let pb = v["id"].as_i64().unwrap();

    // ---- 链内容落库正确 ----
    let rows: Vec<(String, String, f64)> = sqlx::query_as(
        "SELECT from_unit, to_unit, qty FROM product_units WHERE product_id = ? ORDER BY sort_order")
        .bind(pa).fetch_all(&db).await.unwrap();
    assert_eq!(rows.len(), 2, "链A 应有 2 级");
    assert_eq!((rows[0].0.as_str(), rows[0].1.as_str()), ("t_链甲", "t_链乙"));
    assert_eq!((rows[1].0.as_str(), rows[1].1.as_str()), ("t_链乙", "t_链丙"));
    let rows: Vec<(String, String, f64)> = sqlx::query_as(
        "SELECT from_unit, to_unit, qty FROM product_units WHERE product_id = ? ORDER BY sort_order")
        .bind(pb).fetch_all(&db).await.unwrap();
    assert_eq!(rows.len(), 2, "链B 应有 2 级");
    assert_eq!((rows[0].0.as_str(), rows[0].1.as_str()), ("t_链丙", "t_链乙"));

    // ---- 清理 fixture ----
    sqlx::query("DELETE FROM product_units WHERE from_unit LIKE 't\\_链%' OR to_unit LIKE 't\\_链%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM products WHERE name LIKE 't\\_链%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM units WHERE name LIKE 't\\_链%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM categories WHERE name LIKE 't\\_链%'").execute(&db).await.unwrap();
}

/// H2 回归：被多单位链引用的单位删除/改名 → 400 友好提示（原 1452→500）
#[tokio::test]
async fn unit_in_chain_delete_400() {
    let db = pool().await;

    // ---- 清理旧 fixture ----
    sqlx::query("DELETE FROM product_units WHERE from_unit LIKE 't\\_占%' OR to_unit LIKE 't\\_占%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM products WHERE name LIKE 't\\_占%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM units WHERE name LIKE 't\\_占%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM categories WHERE name LIKE 't\\_占%'").execute(&db).await.unwrap();

    // ---- fixture：三级分类 + 计数单位 占甲/占乙 ----
    sqlx::query("INSERT INTO units (name, unit_type, source, alias, created_by, updated_by) VALUES ('t_占甲', 'count', 'custom', 't_占甲', 'test', 'test'), ('t_占乙', 'count', 'custom', 't_占乙', 'test', 'test')")
        .execute(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_占分类', 1, NULL, 'test', 'test')")
        .execute(&db).await.unwrap();
    let (c1,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_占分类'").fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_占二级', 2, ?, 'test', 'test')")
        .bind(c1).execute(&db).await.unwrap();
    let (c2,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_占二级'").fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES ('t_占三级', 3, ?, 'test', 'test')")
        .bind(c2).execute(&db).await.unwrap();
    let (c3,): (i64,) = sqlx::query_as("SELECT id FROM categories WHERE name = 't_占三级'").fetch_one(&db).await.unwrap();

    let app = build_router(AppState { db: db.clone() });
    let token = admin_token(&app, &db, "t_def_admin_occ").await;

    // ---- 建商品：unit=占甲，多单位链 占甲→占乙 ----
    let (st, v) = call(&app, "POST", "/api/products", Some(&token),
        json!({"name": "t_占品", "category_id": c3, "product_type": "count", "unit": "t_占甲",
               "multi_unit": true, "units": [{"to_unit": "t_占乙", "qty": 1}]})).await;
    assert_eq!(st, StatusCode::OK, "建商品应成功: {v}");
    let pid = v["id"].as_i64().unwrap();
    let (uid_yi,): (i64,) = sqlx::query_as("SELECT id FROM units WHERE name = 't_占乙'").fetch_one(&db).await.unwrap();
    let (uid_jia,): (i64,) = sqlx::query_as("SELECT id FROM units WHERE name = 't_占甲'").fetch_one(&db).await.unwrap();

    // ---- DELETE 链中单位 占乙 → 400 含「多单位链引用」 ----
    let (st, v) = call(&app, "DELETE", &format!("/api/units/{uid_yi}"), Some(&token), Value::Null).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "删除链中单位应 400: {v}");
    assert!(v["error"].as_str().unwrap_or("").contains("多单位链引用"), "文案应含「多单位链引用」: {v}");

    // ---- PUT 改名基本单位 占甲 → 400 含「多单位链引用」 ----
    let (st, v) = call(&app, "PUT", &format!("/api/units/{uid_jia}"), Some(&token),
        json!({"name": "t_占甲改", "alias": ""})).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "改名链中基本单位应 400: {v}");
    assert!(v["error"].as_str().unwrap_or("").contains("多单位链引用"), "文案应含「多单位链引用」: {v}");

    // ---- 清理 fixture ----
    sqlx::query("DELETE FROM product_units WHERE product_id = ?").bind(pid).execute(&db).await.unwrap();
    sqlx::query("DELETE FROM products WHERE id = ?").bind(pid).execute(&db).await.unwrap();
    sqlx::query("DELETE FROM units WHERE name LIKE 't\\_占%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM categories WHERE name LIKE 't\\_占%'").execute(&db).await.unwrap();
}
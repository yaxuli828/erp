//! 权限模块集成测试：RBAC 三态合并、admin 锁定、403 门控、数据范围
//! 运行：cargo test（需要本地 MySQL，可用 DATABASE_URL 覆盖）

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use erp_backend::{build_router, AppState};
use serde_json::{json, Value};
use sqlx::mysql::MySqlPool;
use tower::ServiceExt;

const PW: &str = "test123456";
// test123456 的 bcrypt 哈希
const PW_HASH: &str = "$2b$10$c/ViuLe/Hj9sux8VmGnJ9eXeDwAXjFT4UbBqlGgjbKqV0wFZFch9m";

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

#[tokio::test]
async fn rbac_tristate_and_gating() {
    let db = pool().await;

    // ---- 清理旧 fixture ----
    sqlx::query("DELETE rp FROM role_permissions rp JOIN roles r ON r.id = rp.role_id WHERE r.code LIKE 't\\_rbac%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE ur FROM user_roles ur JOIN users u ON u.id = ur.user_id WHERE u.username LIKE 't\\_rbac%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM roles WHERE code LIKE 't\\_rbac%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM users WHERE username LIKE 't\\_rbac%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM units WHERE name LIKE 't\\_rbac%'").execute(&db).await.unwrap();

    // ---- fixture：角色 a/b、用户 admin/u1 ----
    sqlx::query("INSERT INTO roles (code, name, remark) VALUES ('t_rbac_a', '测试角色A', ''), ('t_rbac_b', '测试角色B', '')")
        .execute(&db).await.unwrap();
    let admin_role: (i64,) = sqlx::query_as("SELECT id FROM roles WHERE code = 'admin'")
        .fetch_one(&db).await.unwrap();
    let role_a: (i64,) = sqlx::query_as("SELECT id FROM roles WHERE code = 't_rbac_a'")
        .fetch_one(&db).await.unwrap();
    let role_b: (i64,) = sqlx::query_as("SELECT id FROM roles WHERE code = 't_rbac_b'")
        .fetch_one(&db).await.unwrap();

    sqlx::query("INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by) VALUES ('t_rbac_admin', ?, '测试超管', 'admin', 'test', 'test'), ('t_rbac_u1', ?, '测试用户1', 'operator', 'test', 'test')")
        .bind(PW_HASH).bind(PW_HASH).execute(&db).await.unwrap();
    let u_admin: (i64,) = sqlx::query_as("SELECT id FROM users WHERE username = 't_rbac_admin'")
        .fetch_one(&db).await.unwrap();
    let u1: (i64,) = sqlx::query_as("SELECT id FROM users WHERE username = 't_rbac_u1'")
        .fetch_one(&db).await.unwrap();
    for rid in [admin_role.0, role_a.0, role_b.0] {
        let uid = if rid == admin_role.0 { u_admin.0 } else { u1.0 };
        sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
            .bind(uid).bind(rid).execute(&db).await.unwrap();
    }

    let app = build_router(AppState { db: db.clone() });

    // ---- 登录 ----
    let (st, v) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_rbac_admin", "password": PW})).await;
    assert_eq!(st, StatusCode::OK, "admin 登录应成功: {v}");
    let admin_token = v["token"].as_str().unwrap().to_string();
    assert_eq!(v["user"]["is_admin"], Value::Bool(true));

    let (st, _) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_rbac_u1", "password": PW})).await;
    assert_eq!(st, StatusCode::OK, "u1 登录应成功");
    let (st, v) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_rbac_u1", "password": PW})).await;
    let u1_token = v["token"].as_str().unwrap().to_string();

    // ---- admin 角色不可配置权限 ----
    let (st, _) = call(&app, "PUT", &format!("/api/roles/{}/permissions", admin_role.0),
        Some(&admin_token), json!({"states": {"btn:units:create": "deny"}})).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "admin 角色权限配置应被拒绝");

    // ---- 无权限菜单的用户访问角色接口 403 ----
    let (st, _) = call(&app, "GET", "/api/roles", Some(&u1_token), Value::Null).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "无 menu:permission 应 403");

    // ---- 配置三态：a=deny，b=allow ----
    let (st, _) = call(&app, "PUT", &format!("/api/roles/{}/permissions", role_a.0),
        Some(&admin_token),
        json!({"states": {"menu:units": "allow", "data:units:own": "allow", "btn:units:create": "deny"}})).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = call(&app, "PUT", &format!("/api/roles/{}/permissions", role_b.0),
        Some(&admin_token),
        json!({"states": {"btn:units:create": "allow"}})).await;
    assert_eq!(st, StatusCode::OK);

    // 回读 a 的三态映射
    let (st, v) = call(&app, "GET", &format!("/api/roles/{}/permissions", role_a.0), Some(&admin_token), Value::Null).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["btn:units:create"], Value::String("deny".into()));
    assert_eq!(v["menu:dashboard"], Value::String("none".into()));

    // ---- deny + allow 合并 = 无权 → 403 ----
    let (st, _) = call(&app, "POST", "/api/units", Some(&u1_token),
        json!({"name": "t_rbac_unit"})).await;
    assert_eq!(st, StatusCode::FORBIDDEN, "deny 应压过 allow");

    // ---- none + allow 合并 = 有权 → 200 ----
    let (st, _) = call(&app, "PUT", &format!("/api/roles/{}/permissions", role_a.0),
        Some(&admin_token),
        json!({"states": {"menu:units": "allow", "data:units:own": "allow", "btn:units:create": "none"}})).await;
    assert_eq!(st, StatusCode::OK);
    let (st, v) = call(&app, "POST", "/api/units", Some(&u1_token),
        json!({"name": "t_rbac_unit"})).await;
    assert_eq!(st, StatusCode::OK, "allow 应生效: {v}");
    let unit_id = v["id"].as_i64().unwrap();

    // ---- 数据范围 own：u1 只看到自己建的 ----
    let (st, v) = call(&app, "GET", "/api/units", Some(&u1_token), Value::Null).await;
    assert_eq!(st, StatusCode::OK);
    let names: Vec<&str> = v.as_array().unwrap().iter().filter_map(|u| u["name"].as_str()).collect();
    assert!(names.contains(&"t_rbac_unit"), "own 范围应包含自建单位");
    assert_eq!(names.len(), 1, "own 范围不应看到他人数据: {names:?}");

    // ---- admin 可删除 ----
    let (st, _) = call(&app, "DELETE", &format!("/api/units/{unit_id}"), Some(&admin_token), Value::Null).await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // ---- 清理 fixture ----
    sqlx::query("DELETE FROM units WHERE name LIKE 't\\_rbac%'").execute(&db).await.unwrap();
    sqlx::query("DELETE ur FROM user_roles ur JOIN users u ON u.id = ur.user_id WHERE u.username LIKE 't\\_rbac%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM users WHERE username LIKE 't\\_rbac%'").execute(&db).await.unwrap();
    sqlx::query("DELETE rp FROM role_permissions rp JOIN roles r ON r.id = rp.role_id WHERE r.code LIKE 't\\_rbac%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM roles WHERE code LIKE 't\\_rbac%'").execute(&db).await.unwrap();
}
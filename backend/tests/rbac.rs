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
    assert_eq!(st, StatusCode::FORBIDDEN, "无 menu:permission:roles 应 403");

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

/// 登录态撤销（改密码后旧令牌失效）、列表分页、用户导入事务
#[tokio::test]
async fn token_revoke_paging_and_import() {
    let db = pool().await;

    // ---- 清理旧 fixture ----
    sqlx::query("DELETE ur FROM user_roles ur JOIN users u ON u.id = ur.user_id WHERE u.username LIKE 't\\_rev%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM users WHERE username LIKE 't\\_rev%'").execute(&db).await.unwrap();

    // ---- fixture：管理员与目标用户（同密码 PW，均绑 admin 角色） ----
    let admin_role: (i64,) = sqlx::query_as("SELECT id FROM roles WHERE code = 'admin'")
        .fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by) VALUES ('t_rev_admin', ?, '撤销测试管理员', 'admin', 'test', 'test'), ('t_rev_u1', ?, '撤销测试用户', 'operator', 'test', 'test')")
        .bind(PW_HASH).bind(PW_HASH).execute(&db).await.unwrap();
    for name in ["t_rev_admin", "t_rev_u1"] {
        let (uid,): (i64,) = sqlx::query_as("SELECT id FROM users WHERE username = ?")
            .bind(name).fetch_one(&db).await.unwrap();
        sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
            .bind(uid).bind(admin_role.0).execute(&db).await.unwrap();
    }
    let (u1,): (i64,) = sqlx::query_as("SELECT id FROM users WHERE username = 't_rev_u1'")
        .fetch_one(&db).await.unwrap();

    let app = build_router(AppState { db: db.clone() });

    // ---- 登录取旧令牌，确认初始可用 ----
    let (st, v) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_rev_u1", "password": PW})).await;
    assert_eq!(st, StatusCode::OK);
    let old_token = v["token"].as_str().unwrap().to_string();
    let (st, _) = call(&app, "GET", "/api/auth/me", Some(&old_token), Value::Null).await;
    assert_eq!(st, StatusCode::OK, "新签令牌应可用");

    // ---- 管理员改密码 → 旧令牌被撤销 ----
    let (st, v) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_rev_admin", "password": PW})).await;
    assert_eq!(st, StatusCode::OK);
    let admin_token = v["token"].as_str().unwrap().to_string();
    let (st, v) = call(&app, "PUT", &format!("/api/users/{u1}"), Some(&admin_token),
        json!({"password": "newpass123"})).await;
    assert_eq!(st, StatusCode::OK, "改密码应成功: {v}");
    let (st, _) = call(&app, "GET", "/api/auth/me", Some(&old_token), Value::Null).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "改密码后旧令牌应 401");
    let (st, _) = call(&app, "GET", "/api/units/convert?from=kg&to=g&qty=1", Some(&old_token), Value::Null).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "convert 也应拒绝已撤销令牌");
    let (st, v) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_rev_u1", "password": "newpass123"})).await;
    assert_eq!(st, StatusCode::OK, "新密码应可登录: {v}");

    // ---- 分页：units 列表带 page_size 返回 {items,total,page,page_size} ----
    let (st, v) = call(&app, "GET", "/api/units?page=1&page_size=2", Some(&admin_token), Value::Null).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["page"], json!(1));
    assert_eq!(v["page_size"], json!(2));
    assert!(v["total"].as_i64().unwrap() >= v["items"].as_array().unwrap().len() as i64);
    assert!(v["items"].as_array().unwrap().len() <= 2);

    // ---- 导入事务：一行重复失败 + 一行成功，成功行落库 ----
    let (st, v) = call(&app, "POST", "/api/users/import", Some(&admin_token), json!({
        "items": [
            {"username": "t_rev_u1", "password": PW},
            {"username": "t_rev_new", "password": PW}
        ]
    })).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["created"], json!(1));
    assert_eq!(v["failed"].as_array().unwrap().len(), 1);
    assert_eq!(v["failed"][0]["row"], json!(1), "失败行号应从 1 起（数据行序）");
    let cnt: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users WHERE username = 't_rev_new'")
        .fetch_one(&db).await.unwrap();
    assert_eq!(cnt.0, 1, "导入成功行应落库");

    // ---- 清理 fixture ----
    sqlx::query("DELETE ur FROM user_roles ur JOIN users u ON u.id = ur.user_id WHERE u.username LIKE 't\\_rev%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM users WHERE username LIKE 't\\_rev%'").execute(&db).await.unwrap();
}

/// H1 回归：批次模版数据范围——own 范围用户对他人模版的一切访问（GET/PUT/DELETE）必须 404
#[tokio::test]
async fn batch_template_own_scope() {
    let db = pool().await;

    // ---- 清理旧 fixture ----
    sqlx::query("DELETE FROM batch_templates WHERE name LIKE 't\\_bt\\_%'").execute(&db).await.unwrap();
    sqlx::query("DELETE rp FROM role_permissions rp JOIN roles r ON r.id = rp.role_id WHERE r.code LIKE 't\\_bt\\_%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE ur FROM user_roles ur JOIN users u ON u.id = ur.user_id WHERE u.username LIKE 't\\_bt\\_%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM users WHERE username LIKE 't\\_bt\\_%'").execute(&db).await.unwrap();
    sqlx::query("DELETE FROM roles WHERE code LIKE 't\\_bt\\_%'").execute(&db).await.unwrap();

    // ---- fixture：角色 A（增改删 + own 范围）与角色 B（有按钮权限但无数据范围 = none），用户各一名 ----
    sqlx::query("INSERT INTO roles (code, name, remark) VALUES ('t_bt_a', '测试批次A', ''), ('t_bt_b', '测试批次B', '')")
        .execute(&db).await.unwrap();
    sqlx::query(
        "INSERT INTO role_permissions (role_id, permission_id)
         SELECT r.id, p.id FROM roles r JOIN permissions p
         ON p.code IN ('menu:batch_template', 'btn:batch_template:create', 'btn:batch_template:update',
                       'btn:batch_template:delete', 'data:batch_template:own')
         WHERE r.code = 't_bt_a'",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO role_permissions (role_id, permission_id)
         SELECT r.id, p.id FROM roles r JOIN permissions p
         ON p.code IN ('menu:batch_template', 'btn:batch_template:update', 'btn:batch_template:delete',
                       'btn:batch_template:bind')
         WHERE r.code = 't_bt_b'",
    )
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by) VALUES ('t_bt_a1', ?, '批次测试A', 'operator', 'test', 'test'), ('t_bt_b1', ?, '批次测试B', 'operator', 'test', 'test'), ('t_bt_admin', ?, '批次测试管理员', 'admin', 'test', 'test')")
        .bind(PW_HASH).bind(PW_HASH).bind(PW_HASH).execute(&db).await.unwrap();
    for (uname, rcode) in [("t_bt_a1", "t_bt_a"), ("t_bt_b1", "t_bt_b")] {
        let (uid,): (i64,) = sqlx::query_as("SELECT id FROM users WHERE username = ?").bind(uname).fetch_one(&db).await.unwrap();
        let (rid,): (i64,) = sqlx::query_as("SELECT id FROM roles WHERE code = ?").bind(rcode).fetch_one(&db).await.unwrap();
        sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)").bind(uid).bind(rid).execute(&db).await.unwrap();
    }
    // admin 用户绑内置 admin 角色（数据范围恒 all）
    let admin_role: (i64,) = sqlx::query_as("SELECT id FROM roles WHERE code = 'admin'").fetch_one(&db).await.unwrap();
    let (adm,): (i64,) = sqlx::query_as("SELECT id FROM users WHERE username = 't_bt_admin'").fetch_one(&db).await.unwrap();
    sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)").bind(adm).bind(admin_role.0).execute(&db).await.unwrap();

    let app = build_router(AppState { db: db.clone() });
    let mut tokens = std::collections::HashMap::new();
    for uname in ["t_bt_a1", "t_bt_b1"] {
        let (st, v) = call(&app, "POST", "/api/auth/login", None,
            json!({"username": uname, "password": PW})).await;
        assert_eq!(st, StatusCode::OK, "{uname} 登录应成功: {v}");
        tokens.insert(uname, v["token"].as_str().unwrap().to_string());
    }
    let a = &tokens["t_bt_a1"];
    let b = &tokens["t_bt_b1"];

    // ---- A 创建模版 T1 / T2（T2 用于验证 B 的 DELETE 路径，A 自身删除放最后） ----
    let (st, v) = call(&app, "POST", "/api/batch-templates", Some(a),
        json!({"name": "t_bt_tpl_1"})).await;
    assert_eq!(st, StatusCode::OK, "A 创建模版应成功: {v}");
    let t1 = v["id"].as_i64().unwrap();
    let (st, v) = call(&app, "POST", "/api/batch-templates", Some(a),
        json!({"name": "t_bt_tpl_2"})).await;
    assert_eq!(st, StatusCode::OK, "A 创建模版2应成功: {v}");
    let t2 = v["id"].as_i64().unwrap();

    // ---- B（none 范围）对 T1 的 GET/PUT/DELETE 均 404 ----
    let (st, v) = call(&app, "GET", &format!("/api/batch-templates/{t1}"), Some(b), Value::Null).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "B GET 他人模版应 404: {v}");
    let (st, v) = call(&app, "PUT", &format!("/api/batch-templates/{t1}"), Some(b),
        json!({"name": "t_bt_tpl_1_hack"})).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "B PUT 他人模版应 404: {v}");
    let (st, _) = call(&app, "GET", &format!("/api/batch-templates/{t1}/products"), Some(b), Value::Null).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "B 读他人模版候选商品应 404");
    let (st, v) = call(&app, "PUT", &format!("/api/batch-templates/{t2}/products"), Some(b),
        json!({"product_ids": []})).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "B 写他人模版绑定应 404: {v}");
    let (st, _) = call(&app, "DELETE", &format!("/api/batch-templates/{t2}"), Some(b), Value::Null).await;
    assert_eq!(st, StatusCode::NOT_FOUND, "B DELETE 他人模版应 404");

    // ---- A 对自建模版 PUT 成功；GET 详情正常 ----
    let (st, v) = call(&app, "PUT", &format!("/api/batch-templates/{t1}"), Some(a),
        json!({"name": "t_bt_tpl_1", "attrs": [{"name": "颜色", "attr_type": "text"}]})).await;
    assert_eq!(st, StatusCode::OK, "A 更新自建模版应成功: {v}");
    let (st, _) = call(&app, "GET", &format!("/api/batch-templates/{t1}"), Some(a), Value::Null).await;
    assert_eq!(st, StatusCode::OK, "A 读自建模版应成功");

    // ---- admin（数据范围 all）可读写任意模版（防 scope 判定丢失 is_admin 的回归） ----
    let (st, v) = call(&app, "POST", "/api/auth/login", None,
        json!({"username": "t_bt_admin", "password": PW})).await;
    assert_eq!(st, StatusCode::OK, "t_bt_admin 登录应成功: {v}");
    let admin_tok = v["token"].as_str().unwrap().to_string();
    let (st, v) = call(&app, "GET", &format!("/api/batch-templates/{t1}"), Some(&admin_tok), Value::Null).await;
    assert_eq!(st, StatusCode::OK, "admin 应可读取任意模版: {v}");

    // ---- A DELETE 自建模版成功 ----
    let (st, _) = call(&app, "DELETE", &format!("/api/batch-templates/{t2}"), Some(a), Value::Null).await;
    assert_eq!(st, StatusCode::NO_CONTENT, "A 删除自建模版应成功");

    // ---- 清理 fixture ----
    sqlx::query("DELETE FROM batch_templates WHERE name LIKE 't\\_bt\\_%'").execute(&db).await.unwrap();
    sqlx::query("DELETE ur FROM user_roles ur JOIN users u ON u.id = ur.user_id WHERE u.username LIKE 't\\_bt\\_%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM users WHERE username LIKE 't\\_bt\\_%'").execute(&db).await.unwrap();
    sqlx::query("DELETE rp FROM role_permissions rp JOIN roles r ON r.id = rp.role_id WHERE r.code LIKE 't\\_bt\\_%'")
        .execute(&db).await.unwrap();
    sqlx::query("DELETE FROM roles WHERE code LIKE 't\\_bt\\_%'").execute(&db).await.unwrap();
}
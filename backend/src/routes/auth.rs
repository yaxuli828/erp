use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::auth::{hash_password, issue_token, verify_password, AuthUser};
use crate::error::{AppError, AppResult};
use crate::AppState;

// ---------- 登录限速（内存版）：窗口内失败过多则暂时拒绝 ----------
const LOGIN_MAX_FAILS: u32 = 10;
const LOGIN_FAIL_WINDOW: Duration = Duration::from_secs(15 * 60);
/// 限速表容量上限：防止海量不重复用户名撑大内存（超限即整体清空重新计数）
const LOGIN_FAILS_MAX_ENTRIES: usize = 10_000;

fn login_fails() -> &'static Mutex<HashMap<String, (u32, Instant)>> {
    static FAILS: OnceLock<Mutex<HashMap<String, (u32, Instant)>>> = OnceLock::new();
    FAILS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 限速 key 归一化：MySQL utf8mb4_unicode_ci 大小写不敏感且忽略尾随空格，
/// "Admin"/"admin " 与 "admin" 是同一用户——key 必须同样归一，否则限速可被绕过
fn norm_login_key(username: &str) -> String {
    username.trim().to_lowercase()
}

/// 是否已被限速（窗口内失败次数达到上限）
fn login_blocked(username: &str) -> bool {
    let Ok(m) = login_fails().lock() else { return false };
    m.get(&norm_login_key(username))
        .is_some_and(|(n, t)| *n >= LOGIN_MAX_FAILS && t.elapsed() < LOGIN_FAIL_WINDOW)
}

/// 记录一次登录失败（窗口滚动：距首次失败超过窗口则重新计数）
fn login_record_fail(username: &str) {
    let Ok(mut m) = login_fails().lock() else { return };
    m.retain(|_, (_, t)| t.elapsed() < LOGIN_FAIL_WINDOW);
    // 容量兜底：超限说明正被海量伪造用户名攻击，清空重新计数（宁可放宽也不无限增长）
    if m.len() >= LOGIN_FAILS_MAX_ENTRIES {
        m.clear();
    }
    let e = m.entry(norm_login_key(username)).or_insert((0, Instant::now()));
    e.0 += 1;
}

/// 登录成功后清除失败计数
fn login_clear(username: &str) {
    if let Ok(mut m) = login_fails().lock() {
        m.remove(&norm_login_key(username));
    }
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/login", axum::routing::post(login))
        .route("/me", get(me))
        .route("/bootstrap", get(bootstrap))
        .route("/register", axum::routing::post(register))
}

/// GET /api/auth/bootstrap —— 系统是否处于初始状态（无任何用户）
async fn bootstrap(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&state.db)
        .await?;
    Ok(Json(json!({ "needs_init": count == 0 })))
}

#[derive(Debug, Deserialize)]
pub struct RegisterPayload {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

/// POST /api/auth/register —— 仅当系统没有任何用户时允许，首个用户成为管理员
async fn register(
    State(state): State<AppState>,
    Json(payload): Json<RegisterPayload>,
) -> AppResult<Json<LoginResponse>> {
    // 初始化判定必须原子：GET_LOCK 串行化并发注册，避免两个不同用户名同时读到
    // COUNT=0 双双插入成功，创建出多个初始管理员（COUNT 检查本身无唯一键可兜底）。
    // 注意：COUNT 检查与写入必须在持锁的同一连接上完成（手动 BEGIN/COMMIT），
    // 若用 pool.begin() 会拿到池中另一条连接，检查与写入不再受锁保护，串行化失效。
    let mut conn = state.db.acquire().await?;
    let locked: (Option<i8>,) = sqlx::query_as("SELECT GET_LOCK('erp_bootstrap_register', 5)")
        .fetch_one(&mut *conn)
        .await?;
    if locked.0 != Some(1) {
        return Err(AppError::Internal("系统繁忙，请稍后重试".into()));
    }

    let username = payload.username.trim().to_string();
    if username.is_empty() {
        let _: Result<(Option<i8>,), _> =
            sqlx::query_as("SELECT RELEASE_LOCK('erp_bootstrap_register')")
                .fetch_one(&mut *conn)
                .await;
        return Err(AppError::BadRequest("用户名不能为空".into()));
    }
    if payload.password.len() < 6 {
        let _: Result<(Option<i8>,), _> =
            sqlx::query_as("SELECT RELEASE_LOCK('erp_bootstrap_register')")
                .fetch_one(&mut *conn)
                .await;
        return Err(AppError::BadRequest("密码至少 6 位".into()));
    }

    let result: AppResult<Json<LoginResponse>> = async {
        sqlx::query("BEGIN").execute(&mut *conn).await?;
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
            .fetch_one(&mut *conn)
            .await?;
        if count > 0 {
            let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
            return Err(AppError::Forbidden("系统已存在用户，无法重复初始化".into()));
        }

        let hash = match hash_password(&payload.password) {
            Ok(h) => h,
            Err(e) => {
                let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                return Err(e);
            }
        };
        let res = sqlx::query(
            "INSERT INTO users (username, password_hash, display_name, role) VALUES (?, ?, ?, 'admin')",
        )
        .bind(&username)
        .bind(hash)
        .bind(payload.display_name.as_deref().unwrap_or(""))
        .execute(&mut *conn)
        .await;
        // 锁内并发已串行化，1062 仅作最后兜底
        let id = match res {
            Ok(r) => r.last_insert_id() as i64,
            Err(e) if crate::routes::is_duplicate_key(&e) => {
                let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                return Err(AppError::Forbidden("系统已存在用户，无法重复初始化".into()));
            }
            Err(e) => {
                let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                return Err(e.into());
            }
        };
        // 首个用户绑定 admin 角色
        if let Some(rid) = sqlx::query_as::<_, (i64,)>("SELECT id FROM roles WHERE code = 'admin'")
            .fetch_optional(&mut *conn)
            .await?
        {
            let res = sqlx::query("INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)")
                .bind(id)
                .bind(rid.0)
                .execute(&mut *conn)
                .await;
            if let Err(e) = res {
                let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                return Err(e.into());
            }
        }
        sqlx::query("COMMIT").execute(&mut *conn).await?;
        let token = issue_token(id, &username, "admin", 0)?;
        Ok(Json(LoginResponse {
            token,
            user: UserInfo {
                id,
                username,
                display_name: payload.display_name.unwrap_or_default(),
                role: "admin".to_string(),
                roles: vec!["admin".to_string()],
                permissions: vec![],
                is_admin: true,
            },
        }))
    }
    .await;

    // 释放初始化锁（释放失败不影响已完成的注册结果）
    let _: Result<(Option<i8>,), _> =
        sqlx::query_as("SELECT RELEASE_LOCK('erp_bootstrap_register')")
            .fetch_one(&mut *conn)
            .await;
    drop(conn);
    result
}

#[derive(Debug, Deserialize)]
pub struct LoginPayload {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub token: String,
    pub user: UserInfo,
}

#[derive(Debug, sqlx::FromRow, Serialize)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: String,
    /// 登录态版本（不序列化给前端）
    #[serde(skip)]
    pub token_version: i64,
}

#[derive(Debug, Serialize)]
pub struct UserInfo {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub roles: Vec<String>,
    pub permissions: Vec<String>,
    pub is_admin: bool,
}

impl From<UserRow> for UserInfo {
    fn from(r: UserRow) -> Self {
        let is_admin = r.role == "admin";
        UserInfo {
            id: r.id,
            username: r.username,
            display_name: r.display_name,
            role: r.role,
            roles: vec![],
            permissions: vec![],
            is_admin,
        }
    }
}

/// POST /api/auth/login
async fn login(
    State(state): State<AppState>,
    Json(payload): Json<LoginPayload>,
) -> AppResult<Json<LoginResponse>> {
    let username = payload.username.trim().to_string();
    if username.is_empty() || payload.password.is_empty() {
        return Err(AppError::BadRequest("用户名和密码不能为空".into()));
    }
    if login_blocked(&username) {
        return Err(AppError::TooManyRequests(
            "登录失败次数过多，请 15 分钟后再试".into(),
        ));
    }

    let row: Option<UserRow> = sqlx::query_as(
        "SELECT id, username, display_name, role, token_version FROM users WHERE username = ?",
    )
    .bind(&username)
    .fetch_optional(&state.db)
    .await?;

    let row = match row {
        Some(r) => r,
        None => {
            login_record_fail(&username);
            return Err(AppError::Unauthorized("用户名或密码错误".into()));
        }
    };

    let hash: (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
        .bind(row.id)
        .fetch_one(&state.db)
        .await?;

    if !verify_password(&payload.password, &hash.0) {
        login_record_fail(&username);
        return Err(AppError::Unauthorized("用户名或密码错误".into()));
    }
    login_clear(&username);

    let token = issue_token(row.id, &row.username, &row.role, row.token_version)?;
    let (is_admin, perms) = crate::routes::rbac::load_user_perms(&state.db, row.id).await?;
    let role_codes: Vec<(String,)> =
        sqlx::query_as("SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?")
            .bind(row.id)
            .fetch_all(&state.db)
            .await?;
    let info = crate::routes::auth::UserInfo {
        id: row.id,
        username: row.username,
        display_name: row.display_name,
        role: row.role,
        roles: role_codes.into_iter().map(|r| r.0).collect(),
        permissions: perms,
        is_admin,
    };
    Ok(Json(LoginResponse { token, user: info }))
}

/// GET /api/auth/me —— 当前登录用户信息（同时校验登录态是否已撤销）
async fn me(auth: AuthUser, State(state): State<AppState>) -> AppResult<Json<UserInfo>> {
    crate::routes::rbac::check_token_version(&state.db, &auth).await?;
    let row: Option<UserRow> = sqlx::query_as(
        "SELECT id, username, display_name, role, token_version FROM users WHERE id = ?",
    )
    .bind(auth.id)
    .fetch_optional(&state.db)
    .await?;
    let row = row.ok_or_else(|| AppError::Unauthorized("用户不存在".into()))?;
    let (is_admin, perms) = crate::routes::rbac::load_user_perms(&state.db, row.id).await?;
    let role_codes: Vec<(String,)> =
        sqlx::query_as("SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?")
            .bind(row.id)
            .fetch_all(&state.db)
            .await?;
    Ok(Json(crate::routes::auth::UserInfo {
        id: row.id,
        username: row.username,
        display_name: row.display_name,
        role: row.role,
        roles: role_codes.into_iter().map(|r| r.0).collect(),
        permissions: perms,
        is_admin,
    }))
}
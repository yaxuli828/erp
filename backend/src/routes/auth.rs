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

/// 限速 key 归一化：MySQL utf8mb4_unicode_ci 大小写不敏感、忽略尾随空格，
/// 且**忽略重音**（'ádmin'='admin' 命中同一用户）——key 必须同样归一：
/// NFD 分解后剔除组合记号（主要组合变音标记块），再 trim+lowercase。
/// 否则轮换重音变体可令每个变体独享失败额度，绕过爆破限速
fn norm_login_key(username: &str) -> String {
    use unicode_general_category::{get_general_category, GeneralCategory};
    use unicode_normalization::UnicodeNormalization;
    // NFD 分解后剔除 Mn（组合记号）+ Cf（Format：零宽空格 U+200B、词连接符 U+2060 等）
    // + Cc（Control），再 trim+lowercase。与 Node `[\p{Mn}\p{Cf}\p{Cc}]` 严格同口径。
    // 实测（MySQL 8.4 utf8mb4_unicode_ci）：U+200B/U+2060 权重为零（'ad\u200Bmin' 命中 'admin'），
    // 只剔 Mn 时这些变体独享限速额度可绕过爆破防护；Cf/Cc 一并剔除宁可过度归一
    //（病态用户名共享桶）不可欠归一。手工枚举区间只是 Mn 子集且会误剔 Me，禁止。
    let stripped: String = username
        .nfd()
        .filter(|c| {
            !matches!(
                get_general_category(*c),
                GeneralCategory::NonspacingMark | GeneralCategory::Format | GeneralCategory::Control
            )
        })
        .collect();
    stripped.trim().to_lowercase()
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

// 与 users.rs 同口径（VARCHAR(64)/bcrypt 72 字节）：初始注册同样拒绝超长输入
const USERNAME_MAX: usize = 64;
const DISPLAY_NAME_MAX: usize = 64;
const PASSWORD_MAX: usize = 72;

/// POST /api/auth/register —— 仅当系统没有任何用户时允许，首个用户成为管理员
/// 释放初始化锁：失败须告警——锁随连接滞留至 idle_timeout 才回收，
/// 期间其他注册将超时 500，无告警则无从排查（与下方最终释放路径同口径）
async fn release_bootstrap_lock(conn: &mut sqlx::MySqlConnection) {
    let r: Result<(Option<i8>,), _> =
        sqlx::query_as("SELECT RELEASE_LOCK('erp_bootstrap_register')")
            .fetch_one(conn)
            .await;
    if let Err(e) = r {
        tracing::warn!("register 初始化锁释放失败（将随连接回收）: {e:?}");
    }
}

async fn register(
    State(state): State<AppState>,
    Json(payload): Json<RegisterPayload>,
) -> AppResult<Json<LoginResponse>> {
    // 注：内部事务块返回 (token, username, display, id)，
    // 释放锁后再查库组装 UserInfo（与 login/me 同口径）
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
        release_bootstrap_lock(&mut conn).await;
        return Err(AppError::BadRequest("用户名不能为空".into()));
    }
    // users 表 username/display_name 为 VARCHAR(64)、bcrypt 超 72 字节静默截断：
    // 与 users.rs 同口径先 400，避免 1406→500 与弱口令（不同密码同 hash）
    if username.chars().count() > USERNAME_MAX {
        release_bootstrap_lock(&mut conn).await;
        return Err(AppError::BadRequest(format!("用户名最长 {USERNAME_MAX} 位")));
    }
    let display = payload.display_name.as_deref().unwrap_or("").trim().to_string();
    if display.chars().count() > DISPLAY_NAME_MAX {
        release_bootstrap_lock(&mut conn).await;
        return Err(AppError::BadRequest(format!("显示名最长 {DISPLAY_NAME_MAX} 位")));
    }
    // 密码口径与 users.rs check_password_len 一致：按原始串字符数判 6–72
    // （校验与哈希同用原始串，不因 trim 产生"看似通过却登录失败"的歧义）
    if payload.password.chars().count() < 6 || payload.password.chars().count() > PASSWORD_MAX {
        release_bootstrap_lock(&mut conn).await;
        return Err(AppError::BadRequest("密码长度须在 6–72 位之间".into()));
    }

    let result: AppResult<(String, String, String, i64)> = async {
        sqlx::query("BEGIN").execute(&mut *conn).await?;
        // 事务内查询失败必须 ROLLBACK 后再退出：手动 BEGIN 对 sqlx 不可见，
        // 开放事务若随连接归还池，后续复用该连接的请求会继承旧事务/旧快照
        let count_res: Result<(i64,), sqlx::Error> = sqlx::query_as("SELECT COUNT(*) FROM users")
            .fetch_one(&mut *conn)
            .await;
        let (count,) = match count_res {
            Ok(v) => v,
            Err(e) => {
                let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                return Err(e.into());
            }
        };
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
        .bind(&display)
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
        // 首个用户绑定 admin 角色（查询失败同样 ROLLBACK 后再退出）
        let role_res: Result<Option<(i64,)>, sqlx::Error> =
            sqlx::query_as::<_, (i64,)>("SELECT id FROM roles WHERE code = 'admin'")
                .fetch_optional(&mut *conn)
                .await;
        if let Some(rid) = match role_res {
            Ok(v) => v,
            Err(e) => {
                let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                return Err(e.into());
            }
        } {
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
        // 在 COMMIT 之前签发 token：签发失败则回滚，避免"首个管理员已落库
        // 但调用方拿到 500、重试注册又被告知已存在用户"的状态不一致
        let token = match issue_token(id, &username, "admin", 0) {
            Ok(t) => t,
            Err(e) => {
                let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                return Err(e);
            }
        };
        // COMMIT 失败时回滚清理，避免开放事务随连接归还池
        let commit_res = sqlx::query("COMMIT").execute(&mut *conn).await;
        if commit_res.is_err() {
            let _: Result<_, _> = sqlx::query("ROLLBACK").execute(&mut *conn).await;
        }
        commit_res?;
        Ok((token, username, display, id))
    }
    .await;

    // 释放初始化锁（释放失败不影响已完成的注册结果）
    release_bootstrap_lock(&mut conn).await;
    drop(conn);
    let (token, username, display, id) = result?;
    // 与 login/me 同口径：回包按库中真实角色/权限/超管推导，不再硬编码。
    // 查库失败时降级返回 token（权限置空，客户端可经 /me 补齐）：
    // 账号已落库、COMMIT 已成功，若此处 500 则 token 永远无法交付且无法重新注册
    // （已有用户 403），会造成"注册即丢失"。
    let mut is_admin = false;
    let mut perms: Vec<String> = vec![];
    let mut role_codes: Vec<String> = vec![];
    match crate::routes::rbac::load_user_perms(&state.db, id).await {
        Ok((a, p)) => {
            is_admin = a;
            perms = p;
        }
        Err(e) => tracing::warn!("register 回包权限查询失败，降级返回空权限: {e:?}"),
    }
    match sqlx::query_as::<_, (String,)>(
        "SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => role_codes = rows.into_iter().map(|r| r.0).collect(),
        Err(e) => {
            // 降级按 admin 兜底：注册首个用户必为管理员（admin 角色绑定在同一已提交事务内），
            // 角色查询失败时回包 roles 置 ["admin"]，经下方 is_admin 兜底逻辑得 is_admin=true，
            // 与 Node register 降级回包同形（设计批次 1B M1）
            tracing::warn!("register 回包角色查询失败，降级按 admin 兜底: {e:?}");
            role_codes = vec!["admin".to_string()];
        }
    }
    // is_admin 兜底：权限查询失败而角色查询成功时，若角色集含 admin
    // 仍按超管处理，避免回包 roles=["admin"] 却 is_admin=false 自相矛盾
    // （与 Node loadUserInfo 的 is_admin=roles.includes('admin') 口径一致）
    if !is_admin && role_codes.iter().any(|c| c == "admin") {
        is_admin = true;
    }
    // legacy role 列从库中读取（与 Node loadUserInfo 同口径）；
    // 查询失败时回退 'admin'——与上方 INSERT 写入值一致
    let legacy_role: Option<(String,)> = match sqlx::query_as::<_, (String,)>("SELECT role FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!("register 回包 legacy role 查询失败，回退 'admin': {e:?}");
            None
        }
    };
    Ok(Json(LoginResponse {
        token,
        user: UserInfo {
            id,
            username,
            display_name: display,
            role: legacy_role.map(|r| r.0).unwrap_or_else(|| "admin".to_string()),
            roles: role_codes,
            permissions: perms,
            is_admin,
        },
    }))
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
# 02 · 后端（Rust / Axum）

源码位置：[backend/src/](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src)。集成测试：[backend/tests/rbac.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/tests/rbac.rs)（`cargo test`，需本地 MySQL，`DATABASE_URL` 可覆盖）。

## 1. 模块职责一览

| 模块 | 文件 | 职责 |
|---|---|---|
| 入口 | `main.rs` | dotenv、日志过滤（`RUST_LOG`）、连接池、CORS/Trace 中间件、绑定 `BIND_ADDR` 启动 |
| 库接口 | `lib.rs` | `AppState`、`build_router()`（供集成测试复用，不含 CORS） |
| 数据库 | `db.rs` | `create_pool()`：max 10 连接、懒连接、5s 获取超时 |
| 错误 | `error.rs` | `AppError` 枚举 → HTTP 状态码 + `{"error": msg}` |
| 认证 | `auth.rs` | JWT 签发/解码、`AuthUser` 提取器、bcrypt 哈希/校验 |
| 路由装配 | `routes/mod.rs` | `router()` 把各模块 nest 到 `/api/*` |
| 健康检查 | `routes/health.rs` | `GET /api/health`：`SELECT 1` 成功 200，失败 503 + degraded（数据库错误细节只写日志，不返回客户端） |
| 登录注册 | `routes/auth.rs` | login / me / bootstrap / register |
| 用户管理 | `routes/users.rs` | 用户 CRUD + Excel 批量导入 |
| RBAC | `routes/rbac.rs` | 权限目录、角色 CRUD、角色三态权限设置、**权限判定辅助函数** |
| 单位 | `routes/units.rs` | 单位 CRUD、计重单位换算、导入 |
| 分类 | `routes/categories.rs` | 三级分类树 CRUD、导入 |
| 商品 | `routes/products.rs` | 商品 CRUD、一品多条码、自动编码 |

## 2. 核心类型

### `AppState`（[lib.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/lib.rs#L8-L11)）

```rust
pub struct AppState { pub db: MySqlPool }
```
全局共享状态只有连接池；无配置结构体（其余配置直接读环境变量）。

### `AppError`（[error.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/error.rs)）

| 变体 | HTTP | 响应体 |
|---|---|---|
| `Database(sqlx::Error)` | 500 | `{"error":"数据库操作失败"}`（详情仅记日志） |
| `NotFound(String)` | 404 | `{"error": msg}` |
| `BadRequest(String)` | 400 | 同上 |
| `Unauthorized(String)` | 401 | 同上 |
| `Forbidden(String)` | 403 | 同上 |
| `Internal(String)` | 500 | 通用文案 |

`impl From<sqlx::Error>` 使 `?` 直接把数据库错误转成 500。类型别名 `AppResult<T> = Result<T, AppError>`，几乎所有 handler 返回它。

### `Claims` / `AuthUser`（[auth.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/auth.rs)）

- `Claims { sub, username, role, exp, tv }`：JWT 载荷，过期时间 = 签发 + 24h；`tv` 为登录态版本（签发时取 `users.token_version`，用于撤销校验；旧令牌缺省 0）。
- `jwt_secret()`：读 `JWT_SECRET`，缺省用 `dev-secret-change-me` 并告警；`ERP_ENV=production` 时默认密钥会被 main 拒绝启动。
- `issue_token(user_id, username, role, tv)` / `decode_token(token)`。
- `AuthUser { id, username, tv }` 实现 `FromRequestParts`：从 `Authorization: Bearer <token>` 提取，失败即 401。提取器只验签名与过期时间；**撤销校验**（tv 与库比对）在 `require_perm` / `/api/auth/me` 处执行。**所有受保护 handler 都把 AuthUser 作为参数**。
- `hash_password` / `verify_password`：bcrypt（DEFAULT_COST）。

## 3. 路由装配（[routes/mod.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/mod.rs)）

```rust
Router::new()
    .nest("/api/health",     health::routes())
    .nest("/api/auth",       auth::routes())
    .nest("/api/users",      users::routes())
    .nest("/api/categories", categories::routes())
    .nest("/api/products",   products::routes())
    .nest("/api/units",      units::routes())
    .nest("/api",            rbac::routes())   // /api/permissions、/api/roles...
    .with_state(state)
```

`main.rs` 在此之上再套 `TraceLayer` 与 CORS 层：默认全放开（开发用）；配置 `CORS_ORIGIN`（逗号分隔的 Origin 列表）后只放行这些来源。`ERP_ENV=production` 且 `JWT_SECRET` 未设置或为默认值时**拒绝启动**。

## 4. RBAC 辅助函数（[rbac.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/rbac.rs)）——全后端权限核心

| 函数 | 说明 |
|---|---|
| `load_user_perms(db, user_id) -> (is_admin, Vec<String>)` | 联查 `user_roles × role_permissions × permissions`；**合并规则：任一角色 deny → 无权；否则任一 allow → 有权** |
| `has_perm(db, user_id, code)` | `is_admin` 直接 true，否则查集合 |
| `check_token_version(db, auth)` | 比对 token 的 `tv` 与 `users.token_version`；用户不存在或版本不符（改过密码）→ 401 |
| `require_perm(auth, db, code)` | **先校验登录态（check_token_version），再校验权限**；无权限返回 `Forbidden("缺少权限：{code}")` → 403；所有写接口第一行调用 |
| `require_perm_with(auth, db, code)` | 同 `require_perm`，但额外返回 `(is_admin, 权限集合)`，供下游数据范围复用避免二次查库（units 列表用） |
| `units_scope_from(is_admin, perms)` | 由权限集合派生单位数据范围 `"all"/"own"/"none"`（纯函数，不再查库） |

注意：权限每次实时查库，无缓存；`login`/`me` 响应中携带合并后的 `permissions` 数组供前端门控。共享辅助 `routes::is_duplicate_key`（[routes/mod.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/mod.rs)）识别 MySQL 唯一键冲突（1062），各创建类接口用它把「先查后插」的并发竞态窗口映射为 400/403（roles/units/users/products/register）。

## 5. 各模块关键函数

### auth（[routes/auth.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/auth.rs)）

| handler | 路径 | 逻辑要点 |
|---|---|---|
| `bootstrap` | `GET /api/auth/bootstrap` | `COUNT(*) FROM users == 0` → `{needs_init:true}` |
| `register` | `POST /api/auth/register` | 已有用户 → 403；密码 ≥6 位；插入 users（role='admin'）+ 绑定 admin 角色 + 直接返回 token；用户与角色绑定在**同一事务**内，并发下 username 唯一键冲突（1062）兜底 403，杜绝并发创建双管理员 |
| `login` | `POST /api/auth/login` | 查用户 → bcrypt 校验 → 签 token（带当前 `token_version`）→ 返回 `UserInfo{token, roles[], permissions[], is_admin}`；**限速**：同一用户名 15 分钟内失败 ≥10 次 → 429（内存计数，登录成功即清零） |
| `me` | `GET /api/auth/me` | `check_token_version` → 回查用户 + 合并权限 |

`UserInfo` 是给前端 session 的完整用户档案（id/username/display_name/role/roles/permissions/is_admin）。

### users（[routes/users.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/users.rs)）

- `list` / `create` / `update` / `remove` / `import`，分别要求 `menu:permission:users`、`btn:permission:create|update|delete|import`；`list` 支持可选 `page`/`page_size` 分页。
- `create`/`update`：写 `users` + 事务重建 `user_roles`；`users.role` 是 **legacy 冗余列**（有 admin 角色 → 'admin'，否则 'operator'），与角色表并存同步。`create`/`update` 的全部写入（角色、显示名、密码、updated_by）在**同一事务**内，且输入校验（密码 ≥6）先于任何写入；并发下 username 唯一键冲突（1062）映射为 400。
- **改密码时 `token_version + 1`**：该用户所有旧 JWT 立即失效。
- **审计日志**：改密码（`user.password`）、删除用户（`user.delete`）、用户导入（`user.import`）写入 `audit_logs`；写失败只告警。`remove` 在删除**前**取用户名，保证审计 target 正确。
- 防呆：不能取消自己的 admin 角色（update）、不能删除自己（remove）；`update` 校验 role_ids 存在性（不存在 400），且移除某用户 admin 角色时要求系统至少保留一名管理员绑定。
- `import`：接收前端解析后的 `{items:[...]}`，**整体事务**（任一行 SQL 出错全部回滚），逐行校验（用户名必填/密码≥6/库内与文件内去重/角色编码存在），返回 `{total, created, failed:[{row, cols, reason}]}`——失败行可回传前端导出。
- `user_role_codes(state, user_id)`：查角色编码列表（列表页展示用）。

### rbac（[routes/rbac.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/rbac.rs)）

| handler | 路径 | 要点 |
|---|---|---|
| `permissions` | `GET /api/permissions` | 全量权限目录（code/type/name/parent_code/sort_order），供权限配置界面渲染 |
| `roles` | `GET/POST /api/roles` | 角色列表/创建（code 唯一，并发冲突 1062 → 400） |
| `update_role` / `delete_role` | `PUT/DELETE /api/roles/{id}` | `is_system` 角色不可改删；被用户引用的角色不可删 |
| `role_perms` | `GET /api/roles/{id}/permissions` | 返回 **全量权限三态映射** `{code: allow/deny/none}`（LEFT JOIN 补 none） |
| `set_role_perms` | `PUT /api/roles/{id}/permissions` | admin 角色拒配；校验编码与状态值；事务内整体替换 role_permissions |

### units（[routes/units.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/units.rs)）

- `list`：按 `require_perm_with` 返回的权限集合经 `units_scope_from` 派生范围（none→空数组 / own→`created_by = 当前用户`，权限只查一次库），支持 `?type=weight|count` 与可选 `page`/`page_size` 分页；要求 `menu:units`。
- `create`：只允许新增 **计数单位**（计重单位系统内置）；`source='custom'`。
- `update`/`remove`：`source='system'` 拒改拒删（403）；单位被 products 引用时拒删（占用检查与删除在**同一事务**内 `FOR UPDATE`，收窄竞态窗口）；`create` 并发下 name 唯一键冲突（1062）映射为 400。
- `convert`：`GET /api/units/convert?from=&to=&qty=`，`result = qty * from.base_rate / to.base_rate`（四舍五入 6 位小数），仅计重单位间可换算；**先校验登录态（check_token_version）**，已撤销令牌 401。
- `import`：同 users.import 模式（**整体事务**），逐行去重校验。

### categories（[routes/categories.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/categories.rs)）

- 三级分类树：`level` 由父级推导（父 ≥3 → 「最多支持三级分类」）；`parent_id` 可空。
- `check_sibling_dup`：**同级**下名称唯一（`parent_id <=> ?` 处理 NULL 比较）。
- `remove`：有子分类**或被商品引用**（products.category_id，应用层兜底）时拒删。
- `list`：默认一次返回全量（含 `parent_name`），**树由前端组装**；支持可选 `page`/`page_size` 分页。
- `import`：按「上级分类名称」解析父子关系；名称不唯一/上级不存在/超三级/文件内重复 → 行级失败；**整体事务**。

### products（[routes/products.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/products.rs)）

- `list`：`?category_id=&q=`，q 对 name/spec/条码模糊搜索（LEFT JOIN categories 取分类名）；支持可选 `page`/`page_size` 分页。
- `create`：按 `product_type`（weight/count）分别校验 `btn:maintenance:create_weight|create_count`；同分类下商品同名拒重；**单位必须存在且 `unit_type` 与商品类型一致**。
- 商品编码：`SP + 10 位递增序号`，经 `product_code_seq` 单行表 **`UPDATE ... LAST_INSERT_ID(n+1)` 行锁原子取号**（同一连接读取，避免并发下 MAX+1 重复）。
- 多条码：`normalize_barcodes`（去空去重、无主条码时第一条升主）→ `check_barcodes_unique`（全局唯一）→ 存 `product_barcodes` 子表；`update` 采用「全删重插」策略。`create`/`update` 的商品与条码写入均在**同一事务**内，并发下唯一键冲突（1062）映射为 400「条码已被其他商品使用」。
- `get_one`：返回 `ProductDetail`（商品 + 全部条码数组）。
- `update`：商品类型不可改；`remove`：级联删条码。

## 6. 启动流程（[main.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/main.rs)）

1. `dotenvy::dotenv()` 加载 `backend/.env`（模板 `.env.example`：`DATABASE_URL` / `BIND_ADDR` / `JWT_SECRET` / `RUST_LOG`）。
2. 初始化 tracing（默认 `info,tower_http=debug`）。
3. `db::create_pool(&database_url)` 懒连接；`SELECT 1` 失败仅告警不退出。
4. 组装 `AppState` → `routes::router` → 套 `TraceLayer` + `CorsLayer(Any)`。
5. 绑定 `BIND_ADDR`（默认 `0.0.0.0:8080`）→ `axum::serve`。

## 7. 集成测试（[backend/tests/rbac.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/tests/rbac.rs)）

用 `lib.rs` 导出的 `build_router` + `tower::ServiceExt` 直接对 Router 发请求（无起服务），覆盖：RBAC 三态合并、admin 锁定、403 门控、数据范围、登录态撤销（改密码后旧令牌 401）、列表分页、用户导入事务与失败行号。测试中硬编码了 `test123456` 的 bcrypt 哈希以免每次现算。**运行需本地 MySQL**（默认连 `mysql://root:root@localhost:3306/erp`）。

## 8. dev/api-server.js —— Node 平行实现

[dev/api-server.js](file:///Users/liyaxu/Documents/trae_projects/ERP/dev/api-server.js) 用原生 `node:http` + `mysql2` 重写全部接口，与 Rust 后端**契约一致**，用于无 Rust 工具链的沙箱预览。兼容性要点：

- JWT HS256 手工实现（`crypto.createHmac`），与 `jsonwebtoken` 互认；claims 相同（sub/username/role/exp/tv）。
- 密码用 `bcryptjs`，与 Rust `bcrypt` 互认。
- 权限合并规则复制 `rbac.rs`（deny 优先）；`requirePerm` 同样先比对 `token_version`；**权限码与 Rust 完全一致**（用户管理用 `menu:permission:users`，角色/权限管理用 `menu:permission:roles`，按钮操作用 `btn:permission:*`，不存在 `btn:users:*`）。
- 导入接口同样使用单连接事务（失败行号从 1 起，与 Rust 一致）；商品编码同样走 `product_code_seq` 原子取号；商品 create/update 同样单连接事务 + `ER_DUP_ENTRY`→400。
- 登录/注册响应同样返回 `{token, user}`；登录同样有内存版失败限速（15 分钟 10 次 → 429）；`/api/units/convert` 同样校验登录态，且返回结构与缺省一致（`{from, to, qty, result}`，qty 缺省 1，6 位小数，单位不存在 404）。
- units 列表同样实现 `data:units:all/own` 数据范围与 `?type=` 筛选；units 创建同样只允许计数单位（唯一键冲突 → 400）；角色删除同样拒绝已分配用户的角色；删分类同样检查商品引用；用户创建/改密/导入同样校验密码 ≥6。
- 敏感操作（改密码/删用户/用户导入）同样写 `audit_logs`。
- 环境变量：`MYSQL_HOST/PORT/USER/PASSWORD/DATABASE`、`JWT_SECRET`、`PORT`。
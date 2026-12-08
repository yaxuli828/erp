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
| 批次模版 | `routes/batch_templates.rs` | 模版 CRUD、属性清单（含枚举候选值）维护、商品绑定 |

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
    .nest("/api/batch-templates", batch_templates::routes())
    .nest("/api",            rbac::routes())   // /api/permissions、/api/roles...
    .with_state(state)
```

`main.rs` 在此之上再套 `TraceLayer` 与 CORS 层：默认全放开（开发用）；配置 `CORS_ORIGIN`（逗号分隔的 Origin 列表）后只放行这些来源，**配置了但全部条目解析失败视为配置错误、启动即退出**（空 list 会拒绝一切跨域且无告警，前端整体不可用极难排查）。`ERP_ENV=production` 且 `JWT_SECRET` 未设置或为默认值时**拒绝启动**。

`routes/mod.rs` 还提供三块共享基础设施：

- `PageQuery::resolve()`：可选分页参数归一化（非法 `page_size` → 400，`page` 溢出钳制）。
- `is_duplicate_key`（1062）/ `is_fk_violation`（1452）/ `is_deadlock`（1213/1205）：把并发竞态下的唯一键/外键/死锁错误映射为 400/可重试提示。**错误号判定经 `mysql_number()` 辅助：downcast 到 `MySqlDatabaseError` 用 `number()` 取真实错误号**——`DatabaseError::code()` 返回的是 SQLSTATE（唯一键为 `23000`），直接比对 `"1062"` 永不命中（该 bug 曾使三个函数全部失效，因先查后插掩盖未暴露，批次模版冒烟测试实测发现并修复）。
- **`AdminLock`（管理员变更互斥锁）**：MySQL 命名锁 `GET_LOCK('erp_admin_change', 5)`。命名锁归属**数据库会话**，连接归还池时锁不会消失，因此**必须在临界区结束前显式 `release()`**（在取锁的同一连接上执行 `RELEASE_LOCK`），不能依赖 drop"自动释放"。标准用法：取锁后把临界区放进内层 async 块，块返回后无条件 `release()` 再回传结果——所有提前返回路径都不会泄漏锁。使用方：users 的 create/update（改角色时）/remove（**无条件**，"是否管理员"判定也在锁内）/import（含 admin 行时）。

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
| `register` | `POST /api/auth/register` | 已有用户 → 403；**输入校验与 users.rs 同口径**：用户名非空且 ≤64 **字符**、显示名（trim 后）≤64 **字符**（VARCHAR 按字符计，Rust `chars().count()`）、**密码 trim 后 ≥6 字节且原始串 ≤72 字节**（与 `check_password_len` 完全一致、按字节计——bcrypt 超 72 字节静默截断，不同密码同 hash，必须拒绝；不 trim 时 `"ab    "` 可注册但同密码在用户维护会被拒），违规 400；插入 users（role='admin'）+ 绑定 admin 角色 + 直接返回 token。初始化判定经 `GET_LOCK('erp_bootstrap_register')` 串行化（COUNT 检查与写入在**持锁的同一连接**上手动 BEGIN/COMMIT，池上另取连接会绕开锁）；事务内**每条失败路径都显式 ROLLBACK**（含 COMMIT 失败），不把开放事务带回连接池；**token 在 COMMIT 前签发**，签发失败回滚，避免"用户已落库但调用方 500 且无法重试注册"；并发下 username 唯一键冲突（1062）兜底 403。**所有 RELEASE_LOCK 路径（含 4 条参数校验提前返回）统一经 `release_bootstrap_lock` 释放，失败必告警**——锁滞留至连接回收期间其他注册将超时 500，无告警无从排查。**回包 UserInfo 与 login/me 同口径**：COMMIT 后查库推导真实 `roles[]`/`permissions[]`/`is_admin`（legacy role 列亦从库读，与 Node 一致）；**查库失败降级返回 token**（权限/角色置空 + 日志告警，客户端经 /me 补齐；is_admin 兜底从角色集派生防自相矛盾）——账号已落库时若 500 则 token 无法交付且无法重新注册，避免"注册即丢失" |
| `login` | `POST /api/auth/login` | 查用户 → bcrypt 校验 → 签 token（带当前 `token_version`）→ 返回 `UserInfo{token, roles[], permissions[], is_admin}`；**限速**：同一用户名 15 分钟内失败 ≥10 次 → 429（内存计数，登录成功即清零）。**限速 key 归一化覆盖 unicode_ci 全部可忽略维度**：大小写 + 尾随空格 + **重音** + **零宽/格式字符**（NFD 分解后剔除 **Mn+Cf+Cc** 三类再 trim+lowercase——Rust `unicode-normalization` + `unicode-general-category`（`get_general_category`/`NonspacingMark|Format|Control`）、Node `normalize('NFD').replace(/[\p{Mn}\p{Cf}\p{Cc}]/gu,'')`，双端严格等价；禁止手工枚举区间）。实测（MySQL 8.4）：U+200B 零宽空格、U+2060 词连接符权重为零（'ad\u200Bmin' 命中 'admin' 行）——只剔 Mn 时这些变体独享额度可绕过爆破防护；U+00AD 软连字符**不**忽略（代理声称曾有误，以实测为准）。宁可过度归一（病态用户名共享桶）不可欠归一。**容量兜底语义双端一致**：先剔除窗口外过期条目再判 10000 上限——Node 曾满额直接整表 clear，攻击者可用一次性用户名令其更频繁清空、重置所有正常用户计数缩短限速窗口（第 27 轮修复） |
| `me` | `GET /api/auth/me` | `check_token_version` → 回查用户 + 合并权限 |

`UserInfo` 是给前端 session 的完整用户档案（id/username/display_name/role/roles/permissions/is_admin）。

### users（[routes/users.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/users.rs)）

- `list` / `create` / `update` / `remove` / `import`，分别要求 `menu:permission:users`、`btn:permission:create|update|delete|import`；`list` 支持可选 `page`/`page_size` 分页。
- `create`/`update`：写 `users` + 事务重建 `user_roles`；`users.role` 是 **legacy 冗余列**（有 admin 角色 → 'admin'，否则 'operator'），与角色表并存同步。`create`/`update` 的全部写入（角色、显示名、密码、updated_by）在**同一事务**内，且输入校验（密码 ≥6）先于任何写入；并发下 username 唯一键冲突（1062）映射为 400。`update` 的显示名**先 trim 再校验（≤64）并绑定落库 trim 后的值**（校验用 trim 值而绑定原始值会形成口径分叉；与 import 一致）。
- **改密码时 `token_version + 1`**：该用户所有旧 JWT 立即失效。
- **审计日志**：改密码（`user.password`）、删除用户（`user.delete`）、用户导入（`user.import`）写入 `audit_logs`；写失败只告警。`remove` 在删除**前**取用户名，保证审计 target 正确。
- 防呆：不能取消自己的 admin 角色（update）、不能删除自己（remove）；`update` 校验 role_ids 存在性（不存在 400），且移除某用户 admin 角色时要求系统至少保留一名管理员绑定。**管理员数量检查与写入经 `AdminLock` 串行化**：`update` 在改角色时取锁，`remove` **无条件取锁**（"是否管理员"判定也在锁内，杜绝锁外过期判定绕过防护），`import` 在含 admin 行时取锁；`create` 也持锁（与删除/改角色串行）。
- `import`：接收前端解析后的 `{items:[...]}`，**整体事务**（任一行 SQL 出错全部回滚），逐行校验（用户名必填/长度/密码 6–72/库内与文件内**按小写归一**去重/角色编码存在），返回 `{total, created, failed:[{row, cols, reason}]}`——失败行可回传前端导出；**admin 角色判定大小写不敏感**：`has_admin_row` 预扫描（决定取管理员锁）与 legacy role 列均按 ci 口径判定——预扫描用 `eq_ignore_ascii_case("admin")`、legacy role 按角色查询返回的**库中真实 code** 判定（角色查找走 ci，输入 "ADMIN" 同样绑定 admin 角色；Node 端 `hasAdminRow` 同样 trim+toLowerCase 归一，role_ids 路径经库查询天然 ci）。并发下 1062/1452 按行失败而非整单回滚，**用户插入失败与角色绑定失败两条路径都 `seen.remove` 释放文件内去重占位**（用户行已撤销，否则同文件后续同名行误报"已存在"）；**1213/1205 经 `is_deadlock` 映射为"系统繁忙，请稍后重试（并发导入冲突，本次导入已回滚）"**（users/units/categories 三个 import 一致；该文案经 `AppError::Internal` 会被 error.rs 统一遮蔽为 500"服务器内部错误"，仅进服务端日志——维持"500 不泄漏内部文案"约定，属日志分类改进而非客户端可见提示）。三个 import 路由（users/units/categories）经 `DefaultBodyLimit::max(10MB)` 显式抬高请求体上限（axum 默认 2MB，数万行整包 JSON 会 413；Node readBody 无限制，抬高 Rust 恢复双端一致——第 27 轮）。
- `user_role_codes(state, user_id)`：查角色编码列表（列表页展示用）。

### rbac（[routes/rbac.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/rbac.rs)）

| handler | 路径 | 要点 |
|---|---|---|
| `permissions` | `GET /api/permissions` | 全量权限目录（code/type/name/parent_code/sort_order），供权限配置界面渲染 |
| `roles` | `GET/POST /api/roles` | 角色列表/创建（code 唯一，并发冲突 1062 → 400）；**长度校验**：code ≤64、name ≤64、remark ≤255（对齐 roles 表 VARCHAR 定义）超长 400，避免 1406→500 |
| `update_role` / `delete_role` | `PUT/DELETE /api/roles/{id}` | `is_system` 角色不可改删；被用户引用的角色不可删；`update` 同 create 校验 name ≤64、remark ≤255 |
| `role_perms` | `GET /api/roles/{id}/permissions` | 返回 **全量权限三态映射** `{code: allow/deny/none}`（LEFT JOIN 补 none） |
| `set_role_perms` | `PUT /api/roles/{id}/permissions` | admin 角色拒配（**大小写不敏感判定** `eq_ignore_ascii_case`，与 `load_user_perms` 的 ci 口径一致，防 code 大小写变体绕过守卫）；校验编码与状态值（**顺序：先编码后状态值**，双非法条目报错一致）；事务内整体替换 role_permissions |

### units（[routes/units.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/units.rs)）

- `list`：按 `require_perm_with` 返回的权限集合经 `units_scope_from` 派生范围（none→空数组 / own→`created_by = 当前用户`，权限只查一次库），支持 `?type=weight|count` 与可选 `page`/`page_size` 分页；要求 `menu:units`。
- `create`：只允许新增 **计数单位**（计重单位系统内置）；`source='custom'`；名称（trim 后）≤64、别名（trim 后）≤255 超长 400，**落库同样绑定 trim 后的值**（与 update 同口径）。
- `update`/`remove`：`source='system'` 拒改拒删（403）；改名/删除前**锁单位自身行 `FOR UPDATE`** + 占用检查 + 写入在同一事务（与"商品创建/编辑引用该单位"经单位行锁串行化）；**占用检查与 source 判定均用锁内重读的实时 `name`/`source`**——事务外 `fetch_one` 是过期快照，并发改名（A→B 且有商品引用 B）后用旧名查占用会落空放行，造成悬空引用；**在用单位（被 products.unit 引用）禁止改名**；`create` 并发下 name 唯一键冲突（1062）映射为 400；`create`/`update` 长度校验一致（名称 ≤64、别名 ≤255 → 400）。
- `convert`：`GET /api/units/convert?from=&to=&qty=`，`result = qty * from.base_rate / to.base_rate`（四舍五入 6 位小数），仅计重单位间可换算；**先校验登录态（check_token_version）**，已撤销令牌 401。
- `import`：同 users.import 模式（**整体事务**），逐行去重校验（名称 ≤64/别名 ≤255 按行失败）；并发死锁（1213/1205）经 `is_deadlock` 映射为可重试提示（见 users.import 的 Internal 遮蔽说明）。

### categories（[routes/categories.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/categories.rs)）

- 三级分类树：`level` 由父级推导（父 ≥3 → 「最多支持三级分类」）；`parent_id` 可空。
- `check_sibling_dup`：**同级**下名称唯一（`parent_id <=> ?` 处理 NULL 比较）。
- `create`：上级层级推导、同级查重与插入在**同一事务**内，且上级行 `FOR UPDATE`（与"删除上级分类"经分类行锁串行化，防悬空 parent_id）。名称 `VARCHAR(64)`：`create`/`update` 超长直接 400「分类名称最长 64 位」，避免 1406 → 500。
- `remove`：有子分类**或被商品引用**（products.category_id，应用层兜底）时拒删；**锁自身行 `FOR UPDATE` 后检查再删**（与"新建子分类/在该分类下建商品"串行化）。
- `list`：默认一次返回全量（含 `parent_name`），**树由前端组装**；支持可选 `page`/`page_size` 分页。
- `import`：按「上级分类名称」解析父子关系；名称不唯一/上级不存在/超三级/名称超 64 位/文件内重复 → 行级失败；**整体事务**。名称索引、上级解析、文件内去重与查重均按**小写归一**（categories.name 为 ci 排序规则，大小写不敏感；Node 端 api-server.js 同样小写归一）。插入前对上级行 `FOR UPDATE`（与 create 一致，与"删除上级分类"串行化，防悬空 parent_id）。**死锁提示**：并发导入按文件行序累积上级行锁、引用顺序交错可成环（InnoDB 1213/1205，数据无损自动回滚一方）；`is_deadlock` 将 1213/1205 映射为"系统繁忙，请稍后重试（并发导入冲突，本次导入已回滚）"而非笼统 500（Internal 遮蔽说明见 users.import）。

### products（[routes/products.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/products.rs)）

- `list`：`?category_id=&q=`，q 对 name/spec/条码模糊搜索（LEFT JOIN categories 取分类名）；支持可选 `page`/`page_size` 分页。
- `create`：按 `product_type`（weight/count）分别校验 `btn:maintenance:create_weight|create_count`；同分类下商品同名拒重；**单位必须存在且 `unit_type` 与商品类型一致**；**分类必须为三级分类**（`level = 3` 才通过，非三级 400「商品只能挂在三级分类下」，不存在仍 404；`create`/`update` 同校验）。分类/单位存在性检查与商品写入在**同一事务**内且被引用行 `FOR UPDATE`（分类行、单位行），与"删除分类、单位改名/删除"串行化，防止悬空引用。`update` 同样在事务内锁分类/单位行（`product_type` 为必填请求字段但更新时不改写该列），并**锁商品自身行**——并发编辑同一商品时串行化条码「全删重插」，避免交错产生多条 is_primary=1（该组合无唯一约束）；**锁序固定为 分类→单位→商品自身行**，与 units/categories 的「锁自身行→扫描 products」方向一致——若先锁商品自身行，会与"删除该商品所属分类/改名其单位"（T2 锁 C/U 后扫描 products 命中同一行）形成锁序反转死锁环（InnoDB 检出后 1213→500）。
- 商品编码：`SP + 10 位递增序号`，经 `product_code_seq` 单行表 **`UPDATE ... LAST_INSERT_ID(n+1)` 行锁原子取号**（同一连接读取，避免并发下 MAX+1 重复）。
- 多条码：`normalize_barcodes`（去空去重、无主条码时第一条升主）→ `check_barcodes_unique`（全局唯一）→ 存 `product_barcodes` 子表；`update` 采用「全删重插」策略。`create`/`update` 的商品与条码写入均在**同一事务**内，并发下唯一键冲突（1062）映射为 400「条码已被其他商品使用」。
- `get_one`：返回 `ProductDetail`（商品 + 全部条码数组）。
- `update`：商品类型不可改；`remove`：级联删条码。

### batch_templates（[routes/batch_templates.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/batch_templates.rs)）

- `list`：要求 `menu:batch_template`；数据范围 `data:batch_template:all`→全部 / `own`→仅本人创建 / 都无→空列表（与 units 同口径，权限只查一次库）；`?q=` 名称模糊（先 trim 再判空，纯空格视为不过滤）；可选分页；行内含 `attr_count` / `bound_count` 便于列表展示。
- `create`：要求 `btn:batch_template:create`；`{name, remark?, attrs[]}` 单事务写入模版 + 属性 + 候选值；重名先查后插 → 400「模版 X 已存在」，1062 兜底并发。
- `get_one`：要求 `menu:batch_template`；返回基本信息 + 属性（含候选值，按 sort_order）+ 已绑定商品（product_id/name/code）。
- `update`：要求 `btn:batch_template:update`；**锁模版自身行 `FOR UPDATE`** 后改名查重 + 属性**全量替换**（删除触发候选值级联删，再按入参顺序重写，sort_order=数组下标）；1062 兜底属性名/候选值重复。
- `remove`：要求 `btn:batch_template:delete`；**删除保护**：事务内锁模版行 → COUNT 绑定数 >0 → 400「该模版已绑定 N 个商品，请先解除绑定」；否则删除（属性/候选值 FK CASCADE）。
- `bound_products`（`GET /{id}/products`）：要求 `menu:batch_template`；绑定弹窗商品候选（q 对名称/编码/规格模糊 + 分页），`LEFT JOIN` 标记 `bound_template_id` 供前端禁用他绑商品。
- `set_products`（`PUT /{id}/products`）：要求 `btn:batch_template:bind`；`{product_ids}` 全量设置绑定：入参非法 id（≤0）400、去重 → 事务内**锁模版行 → 商品按 id 升序 `FOR UPDATE`**（锁序对齐全库约定，防死锁环）→ 商品不存在 400 列出缺失 id → 已被**其他**模版占用 400 指明商品名 → 差集 DELETE/INSERT（`product_id UNIQUE` 兜底并发，1062→「商品 X 已绑定其他模版」，1452→「商品不存在」）。
- **属性校验口径**（`validate_attrs`）：属性名非空 ≤64 字符、同模版内去重（**ci 排序规则 → 按小写归一查重**，否则撞 `uq_btattr_name` 变 500）；候选值非空 ≤64 字符、同属性内去重同 ci 口径；`enum` 至少 1 候选值；`default_value` ≤255 字符，`image/video` 类型传默认值 400、`enum` 默认值必须命中候选值；模版名 ≤64、备注 ≤255（均 trim 后判定，字符口径）。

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
- 导入接口同样使用单连接事务（失败行号从 1 起，与 Rust 一致），`items` 必填且为数组（缺失 400，不静默当空导入）；users/import 并发下 `ER_DUP_ENTRY`/`ER_NO_REFERENCED_ROW_2` **按行失败**而非整单回滚（与 Rust 的 1062/1452 行级兜底一致）；商品编码同样走 `product_code_seq` 原子取号；商品 create/update 同样单连接事务 + `ER_DUP_ENTRY`→400。
- 登录/注册响应同样返回 `{token, user}`；登录同样有内存版失败限速（15 分钟 10 次 → 429）；`/api/units/convert` 同样校验登录态，返回结构与缺省一致（`{from, to, qty, result}`，qty 缺省 1，6 位小数，单位不存在 404，**from/to 缺失 400**）。
- **管理员变更互斥锁**：`withAdminLock(fn)` 复刻 Rust `AdminLock`——在专用连接的 finally 中显式 `RELEASE_LOCK`；users 的 create/update（改角色时）/remove（无条件）/import（含 admin 行时）均持锁；remove 的两条 DELETE 在同一事务内且 `affectedRows=0` → 404。import 的 `hasAdminRow` 判定只看 `role` 字符串（大小写不敏感归一——Node 已删除单方面 roles[]/role_ids[] 兼容，与 Rust UserImportItem 接受面一致）。
- **createUser 事务与补偿**：role_ids **去重**；插用户 + 绑角色在同一事务内，角色绑定失败补偿删除已插用户行（避免孤儿用户），1062/1452 映射 400；导入场景以 `ownTx=false` 并入外层导入事务。**角色绑定按场景区分、与 Rust 接受面逐字段对齐（约束 19）：create 仅认 `role_ids`、import 仅认 `role` 字符串，其余字段与 serde 一样静默忽略不绑定**（已删除旧单方面 roles[]/跨场景兼容——曾致"同请求双端均 200 但 Node 绑角色、Rust 不绑"的数据静默分叉）。users 撞唯一键（并发创建同名）`ER_DUP_ENTRY` → 400。legacy role 的 admin 判定**大小写不敏感**（`String(code).toLowerCase() === 'admin'`，对齐 Rust `eq_ignore_ascii_case`——角色查找走 ci，code 可能为 "ADMIN" 变体）。**分类导入上级仅认 `parent` 字段**（无 `parent_name` 回退——回退会让仅含 parent_name 的行在 Node 挂上级、Rust 落根分类，双端 200 但数据静默分叉）。
- **字段校验对齐**：`checkPasswordLen`（trim 后 6–72 **字节**）用于用户创建/导入/改密。**长度口径分两类（务必区分）**：① **VARCHAR 字段按字符计**——用户名/显示名 ≤64、单位 name/alias ≤64/≤255、角色 code/name ≤64、remark ≤255、分类 name ≤64，Rust 用 `chars().count()`、Node 用 `[...s].length`（码点，与 Rust 严格一致——`.length` 按 UTF-16 码元会把 emoji 等增补平面字符计 2 而误拒，第 28 轮修正）；utf8mb4 `VARCHAR(N)` 按**字符**计，N 字符最多 N×4 字节，故按字符判上限不会触发 1406；此前按字节判会误拒合法中文，如 22 个汉字 66 字节被拒而库可存 64 字符）；② **密码按字节计**——trim 后 ≥6、原始 ≤72 **字节**（`Buffer.byteLength` / Rust `str::len`），因 bcrypt 在 72 **字节**处截断（与 VARCHAR 无关，必须按字节）。`display_name` 缺省存**空串**（与 Rust 一致，非用户名）。用户更新与 units 创建/更新的 name/alias **先 trim 再校验并绑定落库 trim 后的值**；角色接口 name 非字符串（数字/对象等）400 拒绝，防类型强转绕过校验后 500。
- **事务对齐**：units 改名/删除、roles 权限整体替换均在单连接事务内（units 还带 `FOR UPDATE` 行锁）；categories 创建/更新返回**完整 Category**（含 parent_name、审计字段与时间）；**register 的 INSERT users + 绑定 admin 角色在同一事务**（失败整体回滚，杜绝"用户已落库但角色绑定失败→孤儿管理员"），**token 在 COMMIT 前签发、loadUserInfo 在 COMMIT 后调用**——loadUserInfo 走连接池另取连接，事务未提交时读不到未提交 INSERT，放进事务内会恒 401；**register 密码口径与 Rust 同改**（trim 后 ≥6 字节、原始串 ≤72 字节）。users PUT 角色绑定 INSERT 有 1062/1452 → 400 映射（与 Rust/Rust create 一致）；units 回包时间统一 DATE_FORMAT ISO 格式（不再 `SELECT *` + dateStrings）；health 同样实际探库（SELECT 1 失败 503 degraded）；PUT roles/{id}/permissions 的 states 必填（缺失 400，防误清空全部权限），校验顺序与 Rust 一致（先编码后状态值）。
- **products/categories 写端点 404 兜底对齐 Rust**：products update 与 **categories update** 的 `UPDATE ... WHERE id=?` 均检查 `affectedRows=0` → 404（并发删除兜底；categories 回查为空也 404，与 Rust `get_one` 口径一致——此前会返回 200 空体）。products create/update 的分类/单位存在性检查在**事务内 FOR UPDATE**（锁序 分类→单位→商品自身行，与 Rust 一致，防锁序反转死锁环）。**affectedRows 语义依赖 mysql2 默认 flags 已含 `FOUND_ROWS`**（UPDATE 返回匹配行数而非变更行数，"编辑未改动"不会误报 404）——切勿配置 `flags: ['-FOUND_ROWS']`：`-` 前缀是从默认集中剔除，会真正关闭该语义并引入误报（第十五轮曾犯此错，第十六轮纠正）。DELETE 不受 FOUND_ROWS 影响，users remove 的 404 判定语义不变。
- **batch-templates 7 端点同样同步实现**（`validateBtTemplate`/`validateBtAttrs` 辅助，长度校验用码点 `[...s].length` 口径）：列表数据范围、删除保护 400、绑定差集与「商品已绑定其他模版」文案、属性名/候选值 ci 小写归一去重均与 Rust 一致；双端冒烟测试 18 项行为一致（仅 `is_required` 0/1 vs bool 属已知暂缓 L-4 家族）。
- units 列表同样实现 `data:units:all/own` 数据范围与 `?type=` 筛选；units 创建同样只允许计数单位（唯一键冲突 → 400）；**units 改名/删除的占用检查与 source 判定同样用事务内 `FOR UPDATE` 重读的实时 `name`/`source`**（对齐 Rust，防事务外过期快照被并发改名绕过致悬空引用）；角色删除同样拒绝已分配用户的角色；删分类同样检查商品引用。
- **500 不泄漏内部细节**：未映射错误只回 `{"error":"服务器内部错误"}`，详细信息仅进日志（与 Rust error.rs 一致）。
- 敏感操作（改密码/删用户/用户导入）同样写 `audit_logs`。
- 环境变量：`MYSQL_HOST/PORT/USER/PASSWORD/DATABASE`、`JWT_SECRET`、`PORT`。
# 01 · 架构总览

## 1. 整体架构图

```
┌─────────────────────────── 浏览器 ───────────────────────────┐
│  SvelteKit SPA（纯客户端，ssr=false）                          │
│  localStorage: erp_token (JWT)                                │
│  session.svelte.js: 用户信息 + 权限编码集合（菜单/按钮门控）     │
│  xlsx 库：浏览器端解析/生成 Excel（模板、导入、失败数据导出）      │
└──────────────────────────────┬───────────────────────────────┘
                               │ HTTP + Authorization: Bearer <JWT>
              dev: Vite proxy  │  /api → http://localhost:8080
┌──────────────────────────────▼───────────────────────────────┐
│  API 服务（二选一，接口契约一致）                                 │
│  ├─ backend/          Rust · Axum 0.8 · SQLx 0.8 · :8080     │
│  └─ dev/api-server.js Node · 原生 http · mysql2 · :8080      │
│     （JWT HS256 / bcrypt 哈希与 Rust 实现互认，可共用同一库）     │
└──────────────────────────────┬───────────────────────────────┘
                               │ SQL（无 ORM，手写 SQL）
┌──────────────────────────────▼───────────────────────────────┐
│  MySQL 8.4（erp 库）                                           │
│  users / roles / permissions / user_roles / role_permissions  │
│  units / categories / products / product_barcodes             │
│  schema 来源：backend/migrations/*.sql（replay-migrations.sh 回放）│
└──────────────────────────────────────────────────────────────┘
```

## 2. 目录结构

```
ERP/
├── backend/                  # Rust 后端（正式实现）
│   ├── src/
│   │   ├── main.rs           # 启动入口：dotenv、日志、连接池、CORS、路由装配
│   │   ├── lib.rs            # AppState + build_router（供集成测试复用）
│   │   ├── db.rs             # MySQL 连接池（懒连接）
│   │   ├── error.rs          # AppError 统一错误 → JSON 响应
│   │   ├── auth.rs           # JWT 签发/校验、AuthUser 提取器、bcrypt
│   │   └── routes/           # 各业务模块路由
│   │       ├── mod.rs        # router() 路由装配
│   │       ├── health.rs     # 健康检查
│   │       ├── auth.rs       # 登录/注册/me/bootstrap
│   │       ├── users.rs      # 用户管理 + Excel 导入
│   │       ├── rbac.rs       # 角色/权限目录/权限判定辅助（核心）
│   │       ├── units.rs      # 单位维护 + 换算 + 导入
│   │       ├── categories.rs # 分类维护（三级树）+ 导入
│   │       └── products.rs   # 商品维护（一品多条码）
│   ├── migrations/           # 建表/种子/权限点 SQL（schema_migrations 表跟踪版本）
│   ├── tests/rbac.rs         # 权限模块集成测试（需本地 MySQL）
│   └── .env.example          # 环境变量模板
├── frontend/                 # SvelteKit 前端
│   ├── src/lib/              # 共享组件与工具（api、session、DataTable…）
│   ├── src/routes/           # 页面路由（(app) 鉴权组 + login）
│   └── tests/parse.test.mjs  # 导入解析逻辑测试（node 直跑）
├── dev/                      # 开发辅助
│   ├── api-server.js         # Node 版 API 服务器（契约与 Rust 一致）
│   ├── replay-migrations.sh  # 幂等迁移回放（schema_migrations 版本跟踪）
│   ├── dev-macos.sh          # macOS 一键开发环境（docker + cargo + vite）
│   ├── bootstrap.sh          # Linux 容器沙箱一键恢复（MariaDB + Node API）
│   └── tests/run-tests.mjs   # API 契约测试入口
├── docker-compose.yml        # 本地 MySQL 8.4（首次启动自动执行 migrations）
└── README.md
```

## 3. 技术栈与依赖

### 后端 `backend/Cargo.toml`

| 依赖 | 版本 | 用途 |
|---|---|---|
| axum | 0.8 | Web 框架（路由、提取器） |
| tokio | 1 | 异步运行时 |
| sqlx | 0.8 | MySQL 连接池与查询（`query_as` 宏风格，无编译期校验） |
| tower-http | 0.6 | CORS、请求日志（TraceLayer） |
| jsonwebtoken | 9 | JWT HS256 签发/校验 |
| bcrypt | 0.15 | 密码哈希 |
| serde / serde_json | — | 序列化 |
| chrono | 0.4 | 时间（JWT exp） |
| dotenvy / tracing / tracing-subscriber | — | 配置与日志 |

### 前端 `frontend/package.json`

| 依赖 | 版本 | 用途 |
|---|---|---|
| svelte | 5（runes 模式：`$state`/`$derived`/`$props`/`$bindable`） | UI |
| @sveltejs/kit | 2 | 路由/构建（adapter-auto） |
| vite | 6 | dev server（`/api` proxy → :8080） |
| xlsx | 0.18 | 浏览器端 Excel 读写（导入功能） |

### dev 辅助 `dev/package.json`

`mysql2`（连接池）+ `bcryptjs`（与 Rust bcrypt 互认）。无 Web 框架，纯 `node:http`。

## 4. 关键设计决策

1. **无 ORM、手写 SQL**：所有查询为 `sqlx::query_as::<_, T>(sql)` 字符串 + `bind`，行映射靠 `FromRow` derive；时间字段统一用 `DATE_FORMAT(..., '%Y-%m-%dT%H:%i:%s')` 格式化为字符串返回前端。
2. **懒连接启动**：`db.rs` 用 `connect_lazy`，数据库不可达时服务照常启动，由 `/api/health` 如实上报 degraded 状态（`main.rs` 中对 `SELECT 1` 失败仅 warn 不退出）。
3. **鉴权在 handler 内完成**：`AuthUser` 实现了 `FromRequestParts`，作为 handler 参数自动解析 Bearer token（401）；`rbac::require_perm` 显式校验权限（403），并先经 `check_token_version` 比对 JWT 的 `tv` 与 `users.token_version`（改密码即撤销旧令牌），没有中间件式 guard。
4. **权限判定实时查库**：`load_user_perms` 每次请求查 `user_roles × role_permissions × permissions`，不做缓存——权限配置改动即时生效。
5. **错误统一化**：`AppError` 枚举 + `IntoResponse`，所有错误输出 `{"error": "<消息>"}` JSON；前端 `api()` 据此弹 toast / 跳登录。
6. **迁移 SQL 文件 + 版本表回放**：`dev/replay-migrations.sh` 用 `schema_migrations` 表记录已应用文件，按文件名序幂等回放（dev-macos.sh / bootstrap.sh 均调用）；docker compose 首次空库启动仍经 `/docker-entrypoint-initdb.d` 全量执行；不用 sqlx migrate。
7. **批量导入为整体事务**：单位/分类/用户导入在单个事务内逐行插入，SQL 出错全部回滚，避免半截导入；业务校验类失败按行记录返回。

## 5. 分层架构图（Mermaid）

```mermaid
flowchart TB
    subgraph browser["浏览器"]
        SPA["SvelteKit SPA（纯客户端 ssr=false）<br/>session.svelte.js：用户 + 权限门控<br/>localStorage：erp_token (JWT)<br/>xlsx：浏览器端解析/生成 Excel"]
    end

    subgraph api["API 服务（二选一，接口契约一致）"]
        RUST["backend/<br/>Rust · Axum 0.8 · SQLx<br/>:8080"]
        NODE["dev/api-server.js<br/>Node · node:http · mysql2<br/>:8080"]
    end

    subgraph db["存储"]
        MYSQL[("MySQL 8.4 · erp 库<br/>users / roles / permissions<br/>units / categories / products<br/>schema ← backend/migrations/*.sql")]
    end

    SPA -- "HTTP + Bearer JWT<br/>dev: Vite proxy /api → :8080" --> RUST
    SPA -. 沙箱预览 .-> NODE
    RUST -- "手写 SQL（无 ORM）" --> MYSQL
    NODE -- "mysql2 连接池" --> MYSQL
    NODE -. "JWT HS256 / bcrypt 互认<br/>可共用同一库" .- RUST
```

## 6. 后端模块依赖关系

```mermaid
flowchart LR
    main["main.rs<br/>启动入口"] --> lib["lib.rs<br/>AppState / build_router"]
    main --> routes
    lib --> routes["routes/mod.rs<br/>router() 装配"]

    routes --> health["health.rs"]
    routes --> rauth["routes/auth.rs"]
    routes --> users["users.rs"]
    routes --> cats["categories.rs"]
    routes --> prods["products.rs"]
    routes --> units["units.rs"]
    routes --> rbac["rbac.rs"]

    rauth --> authmod["auth.rs<br/>JWT / AuthUser / bcrypt"]
    rauth --> rbac
    users --> authmod
    users --> rbac
    cats --> rbac
    prods --> rbac
    units --> rbac
    rbac --> authmod

    authmod --> err["error.rs<br/>AppError"]
    rbac --> err
    users --> err
    cats --> err
    prods --> err
    units --> err
    health --> db["db.rs<br/>连接池"]
```

要点：`rbac.rs` 是权限判定的汇聚点（`require_perm` / `load_user_perms` / `units_scope`），所有业务模块都依赖它；`error.rs` 与 `auth.rs` 是最底层公共模块，不反向依赖任何业务模块。

## 7. 请求处理链路（以「新增商品」为例）

```mermaid
sequenceDiagram
    autonumber
    participant P as 商品维护页<br/>+page.svelte
    participant A as api() 封装<br/>lib/api.js
    participant H as products::create<br/>handler
    participant AU as AuthUser 提取器
    participant R as rbac::require_perm
    participant DB as MySQL

    P->>A: api('/api/products', POST, body)
    A->>A: 附加 Authorization: Bearer <jwt>
    A->>H: POST /api/products
    H->>AU: 解析请求参数
    AU->>AU: decode_token(jwt)
    alt token 无效/过期
        AU-->>A: 401 {"error": "..."}
        A-->>P: throw err(status=401) → 跳登录页
    end
    H->>R: require_perm("btn:maintenance:create_weight")
    R->>DB: check_token_version（tv 比对，改过密码 → 401）
    R->>DB: load_user_perms 查库（deny 优先合并）
    alt 无权限
        R-->>A: 403 {"error": "缺少权限：..."}
    end
    H->>DB: 业务校验（同名/单位类型/条码唯一）
    H->>DB: product_code_seq 原子取号 + INSERT products + product_barcodes
    H-->>A: 200 JSON(Product)
    A-->>P: 刷新列表 / toast

    Note over H,A: 任意 AppError 经 IntoResponse<br/>统一转为 {"error": msg} + 状态码
```

1. 前端页面（`products/maintenance/+page.svelte`）→ `api('/api/products', {method:'POST', body})` → 自动附 `Authorization: Bearer <jwt>`。
2. Axum 路由 `POST /api/products` → handler `products::create`。
3. handler 参数 `AuthUser` 提取器解码 JWT（无效 → 401）。
4. handler 首行 `require_perm(&auth, &state.db, "btn:maintenance:create_weight")` → 先比对 `token_version`（撤销校验），再查库校验权限（无 → 403）。
5. 业务校验（同名商品、单位类型匹配、条码唯一）→ `product_code_seq` 原子取号 → `INSERT` → 返回 JSON。
6. 任何 `AppError` 由 `IntoResponse` 转成 `{"error": msg}` + 对应状态码。
7. 前端拿到非 2xx 抛 `Error(status)`，页面 toast 或跳转。

## 8. 后续增强待办（P3 暂缓项）

架构缺陷检查中评估过但**有意暂缓**的改造项，留作后续迭代参考：

| 项目 | 暂缓理由 | 实施要点（届时） |
|---|---|---|
| 登录 token 改 httpOnly cookie | 需前后端 + 前端 `$lib/api` 大改，相对当前 Bearer 方案收益有限，建议单独立项 | 后端 Set-Cookie（HttpOnly + SameSite）、CSRF 防护、前端去掉 localStorage 与 Authorization 头拼接 |
| 商品/用户等模块数据范围（all/own） | 属业务决策，需先明确各模块可见性规则（own = 仅本人创建？） | 复用 `require_perm_with` + 纯函数派生范围的模式，在对应列表接口加过滤；权限点按 `data:<page>:all\|own` 约定注册 |
| CI 平台配置 | 项目尚无已知托管平台，不预设 | 确定平台后配置 cargo build/test（需 MySQL service）+ 前端 lint/build |
| replay-migrations BASELINE 维护 | 新迁移均写成幂等，现有机制可持续用 | 如未来迁移不再保证幂等，再引入基线滚动策略 |
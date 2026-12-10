# ERP 项目 Code Wiki

> 本 Wiki 由代码仓库分析生成，覆盖项目架构、模块职责、关键类/函数、数据模型与运行方式。

## 文档目录

| 文档 | 内容 |
|---|---|
| [01-架构总览](01-Architecture.md) | 整体架构、目录结构、技术栈、请求链路 |
| [02-后端](02-Backend.md) | Rust/Axum 后端模块、关键类型与函数 |
| [03-前端](03-Frontend.md) | SvelteKit 前端路由、组件与状态管理 |
| [04-数据库](04-Database.md) | 表结构、迁移脚本、ER 关系 |
| [05-权限模型 RBAC](05-RBAC.md) | 权限点体系、三态合并规则、前后端门控 |
| [06-API 参考](06-API.md) | 全部 REST 接口与鉴权要求 |
| [07-开发与运行](07-Running.md) | 本地启动、测试、部署脚本 |
| [08-UI 规范与迭代](08-UI-Iteration.md) | DESIGN.md 设计系统速览、共享组件、条码/多单位领域语义、迭代记录 |
| [09-模块总览与开发地图](09-Modules-Overview.md) | 模块地图、数据模型速查、横切机制、测试体系、已知风险（行为规格见 openspec/specs/） |

## 项目一句话

前后端分离的 ERP 系统：**Rust (Axum + SQLx) 后端 + SvelteKit 前端 + MySQL 8.4**，
当前实现范围为「商品主数据」域：单位维护、分类维护、商品维护，以及完整的 RBAC 权限管理（用户/角色/权限三态配置）。

## 核心特征速览

- **纯客户端 SPA**：前端 `ssr = false`，后端只提供 JSON API；开发期 `/api` 由 Vite 代理到 `:8080`。
- **无默认账号**：首次打开登录页自动进入「创建首个管理员」流程（bootstrap 注册），之后注册关闭。
- **RBAC 三态权限**：每个权限点可设 有权(allow) / 无权(none) / 禁止(deny)；多角色合并时 **deny 优先**；admin 角色默认全权限且不可配置。
- **权限点命名约定**：`menu:<page>`、`btn:<page>:<action>`、`data:<page>:all|own`、`data:<page>:col:<field>`（新功能必须同步注册权限点）。
- **双后端实现**：`backend/`（Rust Axum，正式）与 `dev/api-server.js`（Node，接口契约完全一致的预览/沙箱实现），二者 JWT（HS256）与 bcrypt 哈希互认，可共用同一数据库。
- **Excel 导入**：单位/分类/用户支持模板下载 → 前端解析校验 → 批量提交 → 失败数据回导出的完整链路（`xlsx` 库纯浏览器端解析）；后端在**单个事务**内批量写入，出错整体回滚。
- **登录态撤销**：JWT 携带 `tv`（登录态版本），管理员重置密码后该用户所有旧令牌立即失效（401 需重新登录）。
- **迁移版本化**：`dev/replay-migrations.sh` 以 `schema_migrations` 表跟踪版本，幂等回放、只补新增迁移。
- **列表接口可选分页**：units/categories/products/users 支持 `?page=&page_size=`（不传为全量旧行为）。
- **审计日志**：改密码 / 删除用户 / 用户导入写入 `audit_logs` 表。
- **登录限速**：同一用户名 15 分钟内失败 ≥10 次 → 429（内存版，Rust/Node 各自计数）。
- **外键约束**：user_roles / role_permissions / product_barcodes 均有 CASCADE 外键（迁移 `000025`）。

> 有意暂缓的后续增强项清单见 [01-架构总览 §8](01-Architecture.md)。

## 项目运行方式

> 完整说明见 [07-开发与运行](07-Running.md)。

### 前置条件

Docker（本地 MySQL 8.4）、Rust 工具链（cargo）、Node.js。

### 方式一：标准三进程启动（推荐，本机开发）

```bash
# ① 数据库：首次启动自动执行 backend/migrations/ 建表
docker compose up -d

# ② 后端（:8080）
cd backend && cp .env.example .env && cargo run

# ③ 前端（:5173，/api 代理到 8080）
cd frontend && npm install && npm run dev
```

验证：`curl http://localhost:8080/api/health`，浏览器打开 http://localhost:5173 ——
首次访问会进入「创建首个管理员」流程，创建后即为 admin。

一键脚本（幂等，含健康检查）：

```bash
sh dev/dev-macos.sh        # 启动数据库 + 后端 + 前端
sh dev/dev-macos.sh stop   # 停止后端与前端
```

### 方式二：沙箱 / 无 Rust 工具链（Node API 替代后端）

```bash
sh /workspace/erp/dev/bootstrap.sh   # MariaDB + dev/api-server.js + 前端，幂等一键恢复
# 或手动：cd dev && npm install && node api-server.js（接口契约与 Rust 后端一致）
```

### 方式三：生产构建

```bash
cd backend && cargo build --release     # 生产必须设置 JWT_SECRET、DATABASE_URL
cd frontend && npm run build            # adapter-auto 输出静态产物，SPA 路由需回退到 index.html
```

### 测试

| 套件 | 命令 |
|---|---|
| 后端集成测试（需本地 MySQL） | `cd backend && cargo test` |
| API 契约测试（Node 版后端） | `node dev/tests/run-tests.mjs` |
| 前端解析逻辑测试 | `node frontend/tests/parse.test.mjs` |

## 端口与地址

| 服务 | 地址 | 说明 |
|---|---|---|
| 前端 dev server | http://localhost:5173 | Vite dev，`/api` 代理到后端 |
| 后端 API | http://localhost:8080 | Axum（或 dev/api-server.js） |
| MySQL | 127.0.0.1:3306 | docker compose 启动，库名 `erp`，root/root |
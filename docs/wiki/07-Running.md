# 07 · 开发与运行

本章是项目的完整运行手册：三种运行方式、环境变量、测试、生产部署与常见问题。
快速版摘要见 [Home · 项目运行方式](Home.md#项目运行方式)。

## 0. 运行方式总览

| 方式 | 适用场景 | 组成 | 入口 |
|---|---|---|---|
| ① 标准三进程 | 本机正式开发 | docker MySQL + `cargo run` + `vite dev` | `dev/dev-macos.sh` 一键 |
| ② 沙箱预览 | 无 Rust 工具链 / 容器环境 | MariaDB + `node dev/api-server.js` + `vite dev` | `dev/bootstrap.sh` 一键 |
| ③ 生产构建 | 部署 | release 二进制 + 静态前端产物 | `cargo build --release` / `npm run build` |

三种方式共用同一套数据库 schema（`backend/migrations/`）与接口契约；方式①②可随时切换（JWT/bcrypt 互认、同库共存），但 `JWT_SECRET` 必须一致。

## 1. 前置条件

- Docker（本地 MySQL 8.4）
- Rust 工具链（`cargo`）
- Node.js（前端与 dev 工具）

## 2. 标准启动流程（macOS / 本地）

```mermaid
sequenceDiagram
    autonumber
    participant D as Docker
    participant B as Rust 后端 :8080
    participant F as Vite 前端 :5173
    participant BR as 浏览器

    BR->>D: docker compose up -d
    D->>D: MySQL 8.4 启动<br/>首次：自动执行 migrations/*.sql 建表
    BR->>B: cargo run（.env: DATABASE_URL/JWT_SECRET）
    B->>D: 懒连接池；SELECT 1 失败仅告警
    BR->>F: npm run dev
    BR->>F: 打开 http://localhost:5173
    F->>B: /api/*（Vite proxy 转发）
    BR->>F: 首访 → bootstrap 检测<br/>→ 创建首个管理员
```

```bash
# ① 数据库（首次启动自动执行 backend/migrations/ 建表）
docker compose up -d
# 数据卷为 external: erp-mysql-data（外部管理，防止误删）

# ② 后端
cd backend
cp .env.example .env      # 按需改 DATABASE_URL / JWT_SECRET
cargo run                 # http://localhost:8080

# ③ 前端
cd frontend
npm install
npm run dev               # http://localhost:5173（/api 代理到 8080）

# 验证
curl http://localhost:8080/api/health
```

首次打开 http://localhost:5173 → 登录页显示「创建管理员」表单 → 创建后成为 admin。

### 一键脚本：`dev/dev-macos.sh`

```bash
sh dev/dev-macos.sh        # 启动数据库 + 后端 + 前端（幂等，已运行则跳过）
sh dev/dev-macos.sh stop   # 停掉后端与前端
```

行为：检查 `~/.local` 下便携 Rust/Node 工具链 → `docker compose up -d` 等 MySQL 就绪 → 调用 `dev/replay-migrations.sh` 幂等回放迁移（`schema_migrations` 表跟踪版本，只应用新增迁移）→ 复制 `.env` → 补 npm 依赖 → `nohup cargo run` / `nohup npm run dev`（日志在 `/tmp/erp-backend.log`、`/tmp/erp-frontend.log`）→ 健康检查输出状态。

迁移也可单独手动执行（幂等）：

```bash
sh dev/replay-migrations.sh -- docker exec -i erp-mysql mysql -uroot -proot erp
# 或任意 mysql 客户端：
sh dev/replay-migrations.sh -- mysql -uroot -proot -h 127.0.0.1 erp
```

## 3. 沙箱 / 容器环境：`dev/bootstrap.sh` + `dev/api-server.js`

无 Rust 工具链时的替代路径：MariaDB（apt 安装）+ Node API 服务器（契约与 Rust 一致，JWT/bcrypt 互认）。

```bash
sh /workspace/erp/dev/bootstrap.sh   # 幂等一键：装 MariaDB → 初始化数据目录(工作区内 mysql-data/) → 回放迁移 → npm install → 拉起 API(8080) + 前端(5173)
```

单独启动 Node API：

```bash
cd dev && npm install && node api-server.js
# 环境变量：MYSQL_HOST/PORT/USER/PASSWORD/DATABASE、JWT_SECRET、PORT
```

详见 [dev/README.md](file:///Users/liyaxu/Documents/trae_projects/ERP/dev/README.md)。

## 4. 环境变量

### 后端 `backend/.env`（模板 `.env.example`）

| 变量 | 默认 | 说明 |
|---|---|---|
| `DATABASE_URL` | `mysql://root:root@localhost:3306/erp` | MySQL 连接串 |
| `BIND_ADDR` | `0.0.0.0:8080` | 监听地址 |
| `JWT_SECRET` | 未设→`dev-secret-change-me`（告警） | **生产必须设置**；`ERP_ENV=production` 时为默认值将拒绝启动 |
| `ERP_ENV` | 未设 | 设为 `production` 时强制校验 `JWT_SECRET`（默认密钥直接退出） |
| `CORS_ORIGIN` | 未设→全放开 | 逗号分隔的 Origin 白名单；设置后仅放行列表内来源 |
| `RUST_LOG` | `info,tower_http=debug` | 日志过滤 |

### dev/api-server.js

`MYSQL_HOST(127.0.0.1) MYSQL_PORT(3306) MYSQL_USER(root) MYSQL_PASSWORD(root) MYSQL_DATABASE(erp) JWT_SECRET PORT(8080)`

## 5. 测试

| 套件 | 命令 | 说明 |
|---|---|---|
| 后端集成测试 | `cd backend && cargo test` | [tests/rbac.rs](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/tests/rbac.rs)：RBAC 三态合并、admin 锁定、403 门控、数据范围；需本地 MySQL（`DATABASE_URL` 可覆盖） |
| API 契约测试 | `node dev/tests/run-tests.mjs` | 在独立测试库 `erp_test`（端口 8090）临时起 api-server 实例，覆盖鉴权/单位/分类/用户/角色权限的 CRUD 与导入，跑完自动删库；需本机 MySQL 客户端与 dev/ 依赖 |
| 前端解析测试 | `node frontend/tests/parse.test.mjs` | `parseUnitRows` 的表头识别、缺名、重复、已存在、空文件等分支（无框架，node 直跑，`$lib` 别名靠临时符号链接） |

## 6. 生产部署要点

- 前端：`npm run build`（adapter-auto 输出），静态托管即可——SPA 需将未知路径回退到 index.html（客户端路由）。生产环境需自行配置 `/api` 反向代理或依赖后端 CORS（用 `CORS_ORIGIN` 配置 Origin 白名单，未配置时全放开）。
- 后端：`cargo build --release`，设置 `DATABASE_URL` 与 **`JWT_SECRET`**（必改），`ERP_ENV=production`（默认密钥拒绝启动），`BIND_ADDR` 按需收紧。
- 数据库：docker compose 仅用于本地；生产自行准备 MySQL 8.4，用 `dev/replay-migrations.sh` 回放 `backend/migrations/*.sql`（版本表跟踪、幂等）。

## 7. 常见问题

| 现象 | 原因 / 处理 |
|---|---|
| `/api/health` 返回 degraded | MySQL 未启动或连接串错误；后端设计为不阻塞启动，先起库再看 |
| 登录页一直「加载中…」 | `/api/auth/bootstrap` 请求失败（后端未启动/代理未生效） |
| 登录后闪回登录页 | token 过期（24h）或 `JWT_SECRET` 两端不一致（Rust 与 api-server 混用时必须相同） |
| 迁移没有自动执行 | docker-entrypoint-initdb.d 只在**数据卷为空**时执行；已有库运行 `sh dev/replay-migrations.sh -- <mysql 客户端命令>` 即可（幂等，按 `schema_migrations` 只补新增迁移） |
| MySQL 容器起不来 | 数据卷 `erp-mysql-data` 为 external，需先存在：`docker volume create erp-mysql-data` |
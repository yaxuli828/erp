# ERP

前后端分离的 ERP 系统骨架：

| 层 | 技术 | 位置 | 端口 |
|---|---|---|---|
| 前端 | SvelteKit (Svelte 5 + Vite) | `frontend/` | 5173（dev） |
| 后端 | Rust · Axum · SQLx | `backend/` | 8080 |
| 数据库 | MySQL 8.4 | `docker-compose.yml` | 3306 |

## 目录结构

```
.
├── backend/
│   ├── src/
│   │   ├── main.rs          # 启动入口：连接池、CORS、路由装配
│   │   ├── db.rs            # MySQL 连接池
│   │   ├── error.rs         # 统一错误 → JSON 响应
│   │   └── routes/
│   │       ├── health.rs    # GET /api/health 健康检查
│   │       └── items.rs     # /api/items 示例 CRUD
│   ├── migrations/          # 建表 SQL（docker compose 首次启动自动执行）
│   └── .env.example         # 环境变量模板
├── frontend/                # SvelteKit 应用（/api 代理到后端）
└── docker-compose.yml       # 本地 MySQL
```

## 快速开始

### 1. 启动数据库

```bash
docker compose up -d
```

首次启动会自动执行 `backend/migrations/` 下的建表脚本，创建 `erp` 库和 `items` 表。
默认连接串：`mysql://root:root@localhost:3306/erp`

### 2. 启动后端

```bash
cd backend
cp .env.example .env        # 按需修改 DATABASE_URL
cargo run
```

验证：`curl http://localhost:8080/api/health`

### 3. 启动前端

```bash
cd frontend
npm install
npm run dev
```

打开 http://localhost:5173 。开发服务器上 `/api` 请求会代理到 `http://localhost:8080`。

## API 一览

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/api/health` | 服务与数据库健康检查 |
| GET | `/api/items` | 条目列表（最多 100 条） |
| GET | `/api/items/:id` | 条目详情 |
| POST | `/api/items` | 新建条目 `{name, description?, quantity?}` |
| PUT | `/api/items/:id` | 更新条目（字段可选） |
| DELETE | `/api/items/:id` | 删除条目 |

错误统一返回 `{"error": "..."}`，状态码语义化（400/404/500/503）。

## 后续扩展建议

- 数据库迁移改用 [sqlx-cli](https://github.com/launchbadge/sqlx/tree/main/sqlx-cli)（`sqlx migrate run`）管理版本
- 增加认证（axum-extra / tower-sessions + JWT）
- 业务表按 ERP 模块拆分（库存、订单、采购…），`items` 仅作示例
- 前端引入组件库与状态管理（如 svelte-stores / runes 模式已就位）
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
│   │       └── health.rs    # 健康检查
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

首次启动会自动执行 `backend/migrations/` 下的建表脚本，创建 `erp` 库及业务表。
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

| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/health` | 无 | 服务与数据库健康检查 |
| POST | `/api/auth/login` | 无 | 登录，返回 JWT 与用户信息 |
| GET | `/api/auth/bootstrap` | 无 | 系统是否需要初始注册（无用户时为 true） |
| POST | `/api/auth/register` | 仅初始 | 创建首个管理员（有用户后返回 403） |
| GET | `/api/auth/me` | Bearer | 当前登录用户 |
| GET | `/api/products` | Bearer | 商品列表（?q= 模糊搜索） |
| POST | `/api/products` | Bearer | 新建商品 |
| PUT | `/api/products/:id` | Bearer | 更新商品 |
| DELETE | `/api/products/:id` | Bearer | 删除商品 |
| GET | `/api/units` | Bearer | 单位列表 |
| POST/PUT/DELETE | `/api/units(/:id)` | Bearer | 单位维护 |
| GET | `/api/categories` | Bearer | 分类列表 |
| POST/PUT/DELETE | `/api/categories(/:id)` | Bearer | 分类维护 |
| GET | `/api/users` | Bearer·管理员 | 用户列表 |
| POST | `/api/users` | Bearer·管理员 | 创建用户 `{username, password, display_name?, role?}` |
| PUT | `/api/users/:id` | Bearer·管理员 | 修改显示名/角色/重置密码 |

除 `/api/health` 和 `/api/auth/login` 外，所有接口需要请求头
`Authorization: Bearer <token>`；未登录返回 401，权限不足返回 403。

### 账号与密钥

- **无默认账号**：系统初始化后首次打开登录页会显示「创建管理员」表单，
  注册的第一个用户成为管理员；此后注册接口关闭（仅能由管理员在用户管理中添加用户）
- 角色：`admin`（管理员）/ `operator`（操作员）
- 生产环境务必设置 `JWT_SECRET` 环境变量（见 `backend/.env.example`）

### 前端登录

访问任意页面未登录会跳转 `/login`；登录后进入后台（仪表盘 / 用户管理），
令牌存于 localStorage，过期自动回登录页。

## 后续扩展建议

- 数据库迁移改用 [sqlx-cli](https://github.com/launchbadge/sqlx/tree/main/sqlx-cli)（`sqlx migrate run`）管理版本
- 增加认证（axum-extra / tower-sessions + JWT）
- 业务表按 ERP 模块拆分（库存、订单、采购…）
- 前端引入组件库与状态管理（如 svelte-stores / runes 模式已就位）
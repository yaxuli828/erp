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
| GET | `/api/units` | Bearer | 单位列表 |
| POST/PUT/DELETE | `/api/units(/:id)` | Bearer | 单位维护 |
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
## 权限同步约定（重要）

**任何新功能、新菜单上线时，必须同步注册权限点**，保证权限管理页可配置：

| 新增内容 | 权限点命名 | 同步动作 |
|---|---|---|
| 一级菜单 / 页面 | `menu:<page>` | 迁移脚本插入 permissions；导航按 `session.can('menu:<page>')` 门控 |
| 二级菜单 | `menu:<page>`（parent_code 指向一级） | 同上，树形展示 |
| 页面内控件/按钮（搜索、新增、编辑、删除、列设置、分页等） | `btn:<page>:<action>` | 迁移脚本插入 permissions；前端按钮按 `session.can(...)` 显隐；后端写接口 `require_perm` 校验 |
| 数据范围（全部/仅本人） | `data:<page>:all` / `data:<page>:own` | 迁移脚本插入；列表接口按范围过滤 |
| 表格列可见性 | `data:<page>:col:<field>` | 迁移脚本插入；前端表格列按权限显隐 |

落地位置：
- 权限点种子：`backend/migrations/20261206000007/008*.sql`（新模块用新迁移追加 `INSERT IGNORE`）
- 有效权限合并：任一角色"禁止"→无权；否则任一"有权"→有权；否则无权
- 超级管理员（admin）默认全权限且不可配置

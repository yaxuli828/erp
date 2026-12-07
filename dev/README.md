# 本地预览 / 开发数据库（dev/）

`dev/api-server.js` 是一个纯 Node 实现的 ERP API 服务器，**接口契约与 `backend/` 的 Axum 后端一致**，
但数据存真实 MySQL（schema 与种子来自 `backend/migrations/`），适合在没有 Rust 工具链 / 没有
docker compose 的沙箱环境里做预览，也方便与 Rust 后端共用同一个数据库。

兼容点：

- JWT 为 HS256，密钥取 `JWT_SECRET`（默认 `dev-secret-change-me`），与 Rust `jsonwebtoken` 互认；
- 密码为 bcrypt 哈希（`bcryptjs`），与 Rust `bcrypt` crate 互认；
- 角色/权限合并规则与 `backend/src/routes/rbac.rs` 一致（任一角色 deny → 无权）。

## 启动

```bash
# 1. 准备 MySQL（沙箱内示例：MariaDB；正式环境用 docker compose 的 MySQL 8.4）
mysql -uroot -e "CREATE DATABASE IF NOT EXISTS erp DEFAULT CHARSET utf8mb4 COLLATE utf8mb4_unicode_ci;"
for f in $(ls ../backend/migrations/*.sql | sort); do mysql -uroot -proot erp < "$f"; done

# 2. API 服务器（端口 8080，前端 vite 已把 /api 代理到 8080）
cd dev && npm install && node api-server.js

# 3. 前端
cd frontend && npm install && npm run dev   # http://localhost:5173
```

首次打开登录页会进入「初始化」注册管理员账号；之后用该账号密码登录。

## 跨会话共享数据

MySQL 跑在哪个容器，数据就在哪。同一执行机器上的其他会话工作区把环境变量指过来即可共用同一份数据：

```bash
MYSQL_HOST=<运行MySQL的容器IP> MYSQL_USER=root MYSQL_PASSWORD=root node api-server.js
```

本对话工作区当前实例：容器内 `127.0.0.1:3306`（容器网络 IP `172.18.0.5`），库名 `erp`，账号 `root/root`。
**容器回收后恢复（推荐）**：运行一键脚本，缺什么补什么，幂等可重复执行：

```bash
sh /workspace/erp/dev/bootstrap.sh
```

它会：自动安装缺失的 MariaDB → 用工作区内 `mysql-data/` 数据目录启动（目录随工作区快照保留，数据不丢；目录真的没了才初始化并回放迁移）→ 补齐 dev/ frontend/ 依赖 → 后台拉起 API(8080) 与前端(5173)。

MariaDB 单独手动拉起：`mariadbd --user=root --datadir=/workspace/mysql-data --socket=/run/mysqld/mysqld.sock --port=3306 --bind-address=0.0.0.0 &`。
数据目录放在工作区内（`/workspace/mysql-data`，即工作区根下的 `mysql-data/`），随工作区快照保留，容器回收后数据不丢；
若快照恢复后目录缺失，用 `mariadb-install-db --user=root --datadir=/workspace/mysql-data` 重建并回放 `backend/migrations/` 下全部迁移。

## 自动化测试

```bash
node dev/tests/run-tests.mjs
```

- API 契约测试：在独立测试库 `erp_test` 上临时起一个 api-server 实例，覆盖鉴权/单位/分类/用户/角色权限的增删改查与导入（含多级分类、重复拦截、自保管理员等分支），跑完自动删库清理；
- 前端解析测试：`frontend/tests/parse.test.mjs`，覆盖 `parseUnitRows` 的表头识别、缺名、重复、已存在、空文件等分支。

需要本机 MySQL（脚本用 `mysql` 客户端建测试库）与 `dev/`、`frontend/` 的 npm 依赖。

## 已知限制

- 平台共享预览浏览器跑在执行机上，弹不出本机系统文件对话框，「选择文件」看起来无反应；
  真实文件导入/拖拽请在本地浏览器打开前端地址操作。
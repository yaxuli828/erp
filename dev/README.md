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
MariaDB 为手动拉起：`mariadbd --user=root --datadir=/var/lib/mysql --socket=/run/mysqld/mysqld.sock --port=3306 --bind-address=0.0.0.0 &`，容器重启后需重新执行。

## 已知限制

- 平台共享预览浏览器跑在执行机上，弹不出本机系统文件对话框，「选择文件」看起来无反应；
  开发模式下导入弹窗提供「使用示例数据（开发预览）」入口可走通完整导入流程，
  真实文件导入请在本地浏览器打开前端地址操作。
#!/bin/sh
# ERP 沙箱环境一键恢复/启动（幂等，可重复执行）
#
# 容器回收后新开会话时运行一次即可回到「本地部署」状态：
#   sh /workspace/erp/dev/bootstrap.sh
#
# 做这几件事（缺什么补什么，已有的不动）：
#   1. MariaDB 软件缺失时自动 apt 安装
#   2. 数据目录缺失时自动初始化（数据目录在工作区内 mysql-data/，随快照保留）
#   3. 启动数据库；erp 库为空时回放 backend/migrations/ 全部迁移
#   4. dev/ frontend/ 依赖缺失时自动 npm install
#   5. 后台拉起 API(8080) 与前端(5173)，端口已占用则跳过
set -e
WS=/workspace
ERP=$WS/erp
DATA=$WS/mysql-data
SOCK=/run/mysqld/mysqld.sock
cd "$ERP" || exit 1

# ---- 1. MariaDB 软件 ----
if ! command -v mariadbd >/dev/null 2>&1; then
	echo '[bootstrap] 安装 mariadb-server …'
	apt-get -o APT::Sandbox::User=root update -qq >/dev/null 2>&1 || true
	mkdir -p /tmp/apt-arch/partial
	DEBIAN_FRONTEND=noninteractive apt-get -o APT::Sandbox::User=root -o Dir::Cache::archives=/tmp/apt-arch install -y mariadb-server >/dev/null 2>&1 || true
fi
command -v mariadbd >/dev/null 2>&1 || { echo '[bootstrap] mariadb 安装失败'; exit 1; }

mkdir -p /run/mysqld

# ---- 2. 数据目录 ----
if [ ! -d "$DATA/mysql" ]; then
	echo '[bootstrap] 初始化数据目录 …'
	mariadb-install-db --user=root --datadir="$DATA" --auth-root-authentication-method=normal >/dev/null
fi

# ---- 3. 启动数据库 ----
if ! mysqladmin --socket="$SOCK" ping >/dev/null 2>&1; then
	nohup mariadbd --user=root --datadir="$DATA" --socket="$SOCK" --port=3306 --bind-address=127.0.0.1 >/tmp/mariadb.log 2>&1 &
	for _ in $(seq 1 30); do
		mysqladmin --socket="$SOCK" ping >/dev/null 2>&1 && break
		sleep 1
	done
fi
mysqladmin --socket="$SOCK" ping >/dev/null 2>&1 || { echo '[bootstrap] mariadbd 启动失败，见 /tmp/mariadb.log'; exit 1; }

# ---- 4. root 密码 / erp 库 / 迁移 ----
mysql -uroot --socket="$SOCK" -e "ALTER USER 'root'@'localhost' IDENTIFIED VIA mysql_native_password USING PASSWORD('root'); FLUSH PRIVILEGES;" >/dev/null 2>&1 || true
mysql -uroot -proot -h 127.0.0.1 -e "CREATE DATABASE IF NOT EXISTS erp DEFAULT CHARSET utf8mb4 COLLATE utf8mb4_unicode_ci;"
NT=$(mysql -uroot -proot -h 127.0.0.1 -N -e "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema='erp'" 2>/dev/null || echo x)
if [ "$NT" = "0" ]; then
	echo '[bootstrap] erp 库为空，回放迁移 …'
	for f in $(ls backend/migrations/*.sql | sort); do
		mysql -uroot -proot -h 127.0.0.1 erp < "$f"
	done
fi

# ---- 5. 依赖 ----
[ -d dev/node_modules/mysql2 ] || (cd dev && npm install --no-audit --no-fund >/dev/null 2>&1)
[ -d frontend/node_modules/vite ] || (cd frontend && npm install --no-audit --no-fund >/dev/null 2>&1)

# ---- 6. API 与前端 ----
if ! curl -s -m 2 http://127.0.0.1:8080/api/health >/dev/null 2>&1; then
	(cd dev && nohup node api-server.js >/tmp/api.log 2>&1 &)
fi
if ! curl -s -m 2 -o /dev/null http://127.0.0.1:5173/ >/dev/null 2>&1; then
	(cd frontend && nohup npm run dev >/tmp/vite.log 2>&1 &)
fi
for _ in $(seq 1 20); do
	curl -s -m 2 http://127.0.0.1:8080/api/health >/dev/null 2>&1 && break
	sleep 1
done
for _ in $(seq 1 20); do
	curl -s -m 2 -o /dev/null http://127.0.0.1:5173/ >/dev/null 2>&1 && break
	sleep 1
done

echo '[bootstrap] 状态检查：'
curl -s -m 2 http://127.0.0.1:8080/api/health && echo
curl -s -m 2 -o /dev/null -w 'frontend http %{http_code}\n' http://127.0.0.1:5173/
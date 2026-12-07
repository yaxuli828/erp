#!/bin/sh
# ERP 本地开发环境启动脚本（macOS）
#
# 用法：
#   sh dev/dev-macos.sh          # 启动数据库 + 后端 + 前端
#   sh dev/dev-macos.sh stop     # 停掉后端与前端
#
# 与 dev/bootstrap.sh 的区别：bootstrap.sh 面向 Linux 容器（apt + /workspace），
# 本脚本面向 macOS 本机：数据库走 docker compose，工具链用 ~/.local 下的便携安装。
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

RUST_HOME="$HOME/.local/rust"
NODE_HOME=$(ls -d "$HOME"/.local/node-v* 2>/dev/null | tail -1)
export CARGO_HOME="$HOME/.local/cargo-home"

# ---- 0. 工具链检查 ----
if [ ! -x "$RUST_HOME/bin/cargo" ]; then
	echo "[dev] 缺少 Rust 工具链：$RUST_HOME/bin/cargo"
	echo "      安装：curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
	exit 1
fi
if [ -z "$NODE_HOME" ] || [ ! -x "$NODE_HOME/bin/node" ]; then
	echo "[dev] 缺少 Node：$HOME/.local/node-v*"
	echo "      安装：https://nodejs.org/ 下载 macOS arm64 pkg，或 brew install node"
	exit 1
fi
PATH="$RUST_HOME/bin:$NODE_HOME/bin:$PATH"
export PATH
command -v docker >/dev/null 2>&1 || { echo '[dev] 未找到 docker'; exit 1; }

# ---- stop ----
if [ "$1" = "stop" ]; then
	pkill -f 'target/debug/erp-backend' 2>/dev/null && echo '[dev] 已停止后端' || echo '[dev] 后端未在运行'
	pkill -f 'vite dev --port 5173' 2>/dev/null && echo '[dev] 已停止前端' || echo '[dev] 前端未在运行'
	exit 0
fi

# ---- 1. 数据库 ----
docker compose up -d >/dev/null 2>&1 || true
if ! docker exec erp-mysql mysqladmin ping -h localhost -proot >/dev/null 2>&1; then
	echo '[dev] 等待 MySQL 就绪 …'
	for _ in $(seq 1 30); do
		docker exec erp-mysql mysqladmin ping -h localhost -proot >/dev/null 2>&1 && break
		sleep 1
	done
fi
docker exec erp-mysql mysqladmin ping -h localhost -proot >/dev/null 2>&1 || {
	echo '[dev] MySQL 启动失败：docker logs erp-mysql'
	exit 1
}
NT=$(docker exec erp-mysql mysql -uroot -proot -N -e \
	"SELECT COUNT(*) FROM information_schema.tables WHERE table_schema='erp'" 2>/dev/null || echo 0)
if [ "$NT" = "0" ]; then
	echo '[dev] erp 库为空，回放迁移 …'
	for f in $(ls backend/migrations/*.sql | sort); do
		docker exec -i erp-mysql mysql -uroot -proot erp < "$f"
	done
fi
echo "[dev] 数据库就绪（$NT 张表）"

# ---- 2. 后端 .env ----
[ -f backend/.env ] || cp backend/.env.example backend/.env

# ---- 3. 前端依赖 ----
[ -d frontend/node_modules/vite ] || (cd frontend && npm install --no-audit --no-fund)
[ -d dev/node_modules/mysql2 ] || (cd dev && npm install --no-audit --no-fund)

# ---- 4. 拉起服务 ----
if ! curl -s -m 2 http://127.0.0.1:8080/api/health >/dev/null 2>&1; then
	(cd backend && nohup cargo run > /tmp/erp-backend.log 2>&1 &)
	echo '[dev] 后端启动中 …'
else
	echo '[dev] 后端已在运行'
fi
if ! curl -s -m 2 -o /dev/null http://127.0.0.1:5173/ >/dev/null 2>&1; then
	(cd frontend && nohup npm run dev > /tmp/erp-frontend.log 2>&1 &)
	echo '[dev] 前端启动中 …'
else
	echo '[dev] 前端已在运行'
fi
for _ in $(seq 1 60); do
	curl -s -m 2 http://127.0.0.1:8080/api/health >/dev/null 2>&1 && break
	sleep 1
done
for _ in $(seq 1 30); do
	curl -s -m 2 -o /dev/null http://127.0.0.1:5173/ >/dev/null 2>&1 && break
	sleep 1
done

echo '[dev] 状态：'
curl -s -m 2 http://127.0.0.1:8080/api/health && echo
curl -s -m 2 -o /dev/null -w 'frontend http %{http_code}\n' http://127.0.0.1:5173/
echo '[dev] 打开 http://localhost:5173    停止：sh dev/dev-macos.sh stop'
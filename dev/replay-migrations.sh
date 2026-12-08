#!/bin/sh
# 幂等回放 backend/migrations/*.sql，用 schema_migrations 表记录已应用的迁移。
#
# 用法：sh dev/replay-migrations.sh -- <mysql 客户端命令...>
# 例：
#   sh dev/replay-migrations.sh -- docker exec -i erp-mysql mysql -uroot -proot erp
#   sh dev/replay-migrations.sh -- mysql -uroot -proot -h 127.0.0.1 erp
# 注意：mysql 客户端命令中不能包含带空格的参数（按空白分词）。
#
# 行为：
#   - 空库：按文件名序回放全部迁移
#   - 已记录版本的老库：只回放新增的迁移文件
#   - 从未记录过版本、但已有业务表的老库（本次改造前建库）：
#     将 BASELINE 及之前的迁移标记为已应用（不执行），只回放 BASELINE 之后的新迁移
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

# 改造前已存在的最后一个迁移；此前的文件对存量库视为已应用
BASELINE="20261206000022_product_delete_perm.sql"

[ $# -gt 0 ] || { echo "用法: sh dev/replay-migrations.sh -- <mysql 客户端命令...>"; exit 1; }
[ "$1" = "--" ] && shift
[ $# -gt 0 ] || { echo "缺少 mysql 客户端命令"; exit 1; }
RUNNER="$*"

# SQL 一律走 stdin 喂给 mysql 客户端，避免嵌套引号问题。
# 强制 utf8mb4：客户端默认字符集不是 utf8mb4 时，迁移文件里的中文（如权限点名）
# 会被按 latin1 解读后转码写入，产生双重编码乱码（批次模版权限点名曾因此损坏）
run_sql() { printf '%s\n' "$1" | $RUNNER --default-character-set=utf8mb4 -N; }
exec_file() { $RUNNER --default-character-set=utf8mb4 < "$1"; }

# 版本表
run_sql "CREATE TABLE IF NOT EXISTS schema_migrations (
    filename   VARCHAR(190) NOT NULL PRIMARY KEY,
    applied_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci"

# 老库（无版本记录但已有业务表）：把 BASELINE 及之前的迁移标记为已应用
applied=$(run_sql "SELECT filename FROM schema_migrations")
nt=$(run_sql "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name <> 'schema_migrations'" || echo 0)
if [ -z "$applied" ] && [ "$nt" != "0" ]; then
	echo "[migrations] 检测到存量库（$nt 张表），将 $BASELINE 及之前的迁移标记为已应用"
	for f in $(ls backend/migrations/*.sql | sort); do
		name=$(basename "$f")
		[ "$name" = "$BASELINE" ] && break
		run_sql "INSERT IGNORE INTO schema_migrations (filename) VALUES ('$name')"
	done
	run_sql "INSERT IGNORE INTO schema_migrations (filename) VALUES ('$BASELINE')"
	applied=$(run_sql "SELECT filename FROM schema_migrations")
fi

# 逐个回放未应用的迁移
count=0
for f in $(ls backend/migrations/*.sql | sort); do
	name=$(basename "$f")
	if printf '%s\n' "$applied" | grep -qx "$name"; then
		continue
	fi
	echo "[migrations] 应用 $name"
	exec_file "$f"
	run_sql "INSERT INTO schema_migrations (filename) VALUES ('$name')"
	count=$((count + 1))
done
echo "[migrations] 完成，本次应用 $count 个迁移"
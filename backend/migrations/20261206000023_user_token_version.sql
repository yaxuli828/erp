-- 登录态版本：修改密码时 +1，使该用户此前签发的 JWT 全部失效
-- 幂等：docker initdb 与 replay-migrations.sh 可能都对同一库执行过，列已存在时跳过
SET @col_exists := (
    SELECT COUNT(*) FROM information_schema.columns
    WHERE table_schema = DATABASE() AND table_name = 'users' AND column_name = 'token_version'
);
SET @ddl := IF(@col_exists = 0,
    'ALTER TABLE users ADD COLUMN token_version INT NOT NULL DEFAULT 0',
    'DO 0');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;
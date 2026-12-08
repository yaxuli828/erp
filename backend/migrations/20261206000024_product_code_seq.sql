-- 商品编码序号表：单行计数，避免 MAX(code)+1 的并发竞态
-- 本文件幂等：CREATE IF NOT EXISTS + INSERT IGNORE，重复执行不会重置已递增的序号
CREATE TABLE IF NOT EXISTS product_code_seq (
    id SMALLINT NOT NULL PRIMARY KEY,
    n    BIGINT NOT NULL DEFAULT 0
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- 仅当序号行不存在时，以现存商品编码的最大序号初始化
INSERT IGNORE INTO product_code_seq (id, n)
SELECT 1, COALESCE(MAX(CAST(SUBSTRING(code, 3) AS UNSIGNED)), 0)
FROM products WHERE code LIKE 'SP%';
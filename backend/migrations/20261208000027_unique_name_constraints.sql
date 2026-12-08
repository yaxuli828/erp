-- 唯一性约束兜底：同分类下商品同名、同级下分类同名
-- 背景：应用层"先查后插"在并发下可产生重复数据（TOCTOU），且两表均无对应唯一键，1062 无从生效。
-- 幂等：先清理历史重复行，再按 information_schema 判断约束/生成列是否已存在。

-- 1) 商品：清理同分类同名的历史重复行（保留 id 最小的一条）
DELETE p1 FROM products p1
JOIN products p2 ON p1.name = p2.name AND p1.category_id = p2.category_id AND p1.id > p2.id;

-- 2) 商品：(name, category_id) 唯一键
SET @x := (SELECT COUNT(*) FROM information_schema.STATISTICS
    WHERE table_schema = DATABASE() AND table_name = 'products' AND index_name = 'uq_products_name_cat');
SET @ddl := IF(@x = 0,
    'ALTER TABLE products ADD UNIQUE KEY uq_products_name_cat (name, category_id)',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

-- 3) 分类：清理同级同名的历史重复行（parent_id 为 NULL 时按同一级比较；保留 id 最小的一条）
DELETE c1 FROM categories c1
JOIN categories c2 ON c1.name = c2.name
    AND (c1.parent_id = c2.parent_id OR (c1.parent_id IS NULL AND c2.parent_id IS NULL))
    AND c1.id > c2.id;

-- 4) 分类：parent_id 可空，而 MySQL 唯一索引允许多个 NULL 共存，
--    用生成列把 NULL 归一为 0 后再建 (name, parent_key) 唯一键
SET @x := (SELECT COUNT(*) FROM information_schema.COLUMNS
    WHERE table_schema = DATABASE() AND table_name = 'categories' AND column_name = 'parent_key');
SET @ddl := IF(@x = 0,
    'ALTER TABLE categories ADD COLUMN parent_key BIGINT GENERATED ALWAYS AS (COALESCE(parent_id, 0)) STORED',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @x := (SELECT COUNT(*) FROM information_schema.STATISTICS
    WHERE table_schema = DATABASE() AND table_name = 'categories' AND index_name = 'uq_categories_name_parent');
SET @ddl := IF(@x = 0,
    'ALTER TABLE categories ADD UNIQUE KEY uq_categories_name_parent (name, parent_key)',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;
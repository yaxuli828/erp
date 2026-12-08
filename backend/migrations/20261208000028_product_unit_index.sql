-- 为 products.unit 建索引：units 删除前的占用检查
-- （SELECT ... FROM products WHERE unit = ? FOR UPDATE）原本无索引可用，会近全表扫描并加锁。
-- 幂等：按 information_schema 判断索引是否已存在。
SET @x := (SELECT COUNT(*) FROM information_schema.STATISTICS
    WHERE table_schema = DATABASE() AND table_name = 'products' AND index_name = 'idx_products_unit');
SET @ddl := IF(@x = 0,
    'ALTER TABLE products ADD KEY idx_products_unit (unit)',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;
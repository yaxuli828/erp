-- 商品维护：商品编码（SP + 10 位序号，共 12 位，创建时自动递增）
ALTER TABLE products
    ADD COLUMN code VARCHAR(12) NOT NULL DEFAULT '' COMMENT '商品编码' AFTER id;

-- 历史数据（如有）按 id 顺序回填编码
UPDATE products p
JOIN (
    SELECT id, ROW_NUMBER() OVER (ORDER BY id) AS rn FROM products
) t ON t.id = p.id
SET p.code = CONCAT('SP', LPAD(t.rn, 10, '0'));

ALTER TABLE products ADD UNIQUE KEY uq_products_code (code);
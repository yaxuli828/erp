-- 商品维护：一品多条码（主条码 + 附加条码）独立子表
CREATE TABLE IF NOT EXISTS product_barcodes (
    id         BIGINT      NOT NULL AUTO_INCREMENT PRIMARY KEY,
    product_id BIGINT      NOT NULL COMMENT '商品',
    barcode    VARCHAR(64) NOT NULL COMMENT '条码',
    is_primary TINYINT     NOT NULL DEFAULT 0 COMMENT '1=主条码',
    created_at DATETIME    NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE KEY uq_products_barcode (barcode),
    KEY idx_pb_product (product_id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- 历史主条码迁入新表
INSERT IGNORE INTO product_barcodes (product_id, barcode, is_primary)
SELECT id, barcode, 1 FROM products WHERE barcode <> '';

-- 条码改存子表，删除旧列
ALTER TABLE products DROP COLUMN barcode;
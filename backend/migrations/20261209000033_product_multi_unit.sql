-- 商品多单位转换：products 加"是否开启多单位"开关 + product_units 转换链子表
-- 幂等：加列/建表/外键均按 information_schema 判断是否已存在。

-- 1) products.multi_unit 开关（0=未开启，1=开启多单位）
SET @x := (SELECT COUNT(*) FROM information_schema.COLUMNS
    WHERE table_schema = DATABASE() AND table_name = 'products' AND column_name = 'multi_unit');
SET @ddl := IF(@x = 0,
    "ALTER TABLE products ADD COLUMN multi_unit TINYINT(1) NOT NULL DEFAULT 0 COMMENT '是否开启多单位' AFTER brand",
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

-- 2) 转换链子表：一行 = 一级转换（1 个 to_unit = qty 个 from_unit）
--    计重商品首级为 计重→计数（毛重/皮重/净重），后续级及计数商品各级为 计数→计数（数量倍数）
CREATE TABLE IF NOT EXISTS product_units (
    id           BIGINT        NOT NULL AUTO_INCREMENT,
    product_id   BIGINT        NOT NULL COMMENT '所属商品',
    sort_order   INT           NOT NULL DEFAULT 0 COMMENT '链上级序，从 0 起；首级 from_unit 恒为商品基本单位',
    from_unit    VARCHAR(64)   NOT NULL COMMENT '源单位名（units.name）',
    to_unit      VARCHAR(64)   NOT NULL COMMENT '目标单位名（units.name）',
    qty          DOUBLE NOT NULL DEFAULT 0 COMMENT '数量倍数：1 个 to_unit = qty 个 from_unit（计重首级无意义，存 0）',
    gross_weight DOUBLE NULL COMMENT '毛重（仅计重商品首级）',
    tare_weight  DOUBLE NULL COMMENT '皮重（仅计重商品首级）',
    net_weight   DOUBLE NULL COMMENT '净重 = 毛重 - 皮重（仅计重商品首级，冗余存储便于查询）',
    created_by   VARCHAR(64)   NOT NULL DEFAULT '',
    updated_by   VARCHAR(64)   NOT NULL DEFAULT '',
    created_at   DATETIME      NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at   DATETIME      NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    PRIMARY KEY (id),
    UNIQUE KEY uq_pu_product_sort (product_id, sort_order),
    KEY idx_pu_to_unit (to_unit)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci COMMENT = '商品多单位转换链';

-- 3) 外键：商品删除级联清理转换链；转换链引用的单位禁止被删除（RESTRICT，
--    与 units 改名/删除对 products.unit 的占用防护同口径）
SET @x := (SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS
    WHERE table_schema = DATABASE() AND table_name = 'product_units' AND constraint_name = 'fk_pu_product');
SET @ddl := IF(@x = 0,
    'ALTER TABLE product_units ADD CONSTRAINT fk_pu_product FOREIGN KEY (product_id) REFERENCES products (id) ON DELETE CASCADE',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @x := (SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS
    WHERE table_schema = DATABASE() AND table_name = 'product_units' AND constraint_name = 'fk_pu_from_unit');
SET @ddl := IF(@x = 0,
    'ALTER TABLE product_units ADD CONSTRAINT fk_pu_from_unit FOREIGN KEY (from_unit) REFERENCES units (name) ON DELETE RESTRICT',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @x := (SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS
    WHERE table_schema = DATABASE() AND table_name = 'product_units' AND constraint_name = 'fk_pu_to_unit');
SET @ddl := IF(@x = 0,
    'ALTER TABLE product_units ADD CONSTRAINT fk_pu_to_unit FOREIGN KEY (to_unit) REFERENCES units (name) ON DELETE RESTRICT',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;
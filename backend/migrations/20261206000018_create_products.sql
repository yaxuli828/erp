-- 商品维护：商品主数据（计重 / 计数）
CREATE TABLE IF NOT EXISTS products (
    id           BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    name         VARCHAR(128) NOT NULL COMMENT '商品名称',
    category_id  BIGINT       NOT NULL COMMENT '所属分类',
    product_type ENUM('weight','count') NOT NULL DEFAULT 'count' COMMENT '计重 / 计数',
    unit         VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '计量单位',
    spec         VARCHAR(128) NOT NULL DEFAULT '' COMMENT '规格',
    barcode      VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '条码',
    created_by   VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '建立人',
    updated_by   VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '修改人',
    created_at   DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at   DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    KEY idx_category (category_id),
    KEY idx_name (name)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- 权限点同步注册
INSERT IGNORE INTO permissions (code, type, name, parent_code, sort_order) VALUES
    ('menu:maintenance',             'menu',   '商品维护',    'menu:products',   3),
    ('btn:maintenance:search',       'button', '搜索',        'menu:maintenance', 1),
    ('btn:maintenance:create_weight','button', '新增计重商品', 'menu:maintenance', 2),
    ('btn:maintenance:create_count', 'button', '新增计数商品', 'menu:maintenance', 3),
    ('btn:maintenance:cols',         'button', '列设置',      'menu:maintenance', 4);
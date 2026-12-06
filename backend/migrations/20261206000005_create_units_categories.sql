-- 商品主数据附属：单位与分类
-- 计重单位由系统内置（含以克为基准的换算率），不可增删改；计数单位由用户维护
CREATE TABLE IF NOT EXISTS units (
    id         BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    name       VARCHAR(64)  NOT NULL UNIQUE COMMENT '单位名称',
    unit_type  ENUM('weight', 'count') NOT NULL DEFAULT 'count' COMMENT '计重/计数',
    base_rate  DOUBLE       NULL COMMENT '计重单位：相对克(g)的换算率',
    source     ENUM('system', 'custom') NOT NULL DEFAULT 'custom' COMMENT '来源：系统内置/自定义',
    remark     VARCHAR(255) NOT NULL DEFAULT '' COMMENT '备注',
    created_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- 内置计重单位（换算率以 g 为基准，两两转换由系统派生）
INSERT INTO units (name, unit_type, base_rate, source, remark) VALUES
    ('g',  'weight', 1,        'system', '克'),
    ('kg', 'weight', 1000,     'system', '千克'),
    ('T',  'weight', 1000000,  'system', '吨'),
    ('两', 'weight', 50,       'system', '1两=50g'),
    ('斤', 'weight', 500,      'system', '1斤=500g'),
    ('公斤', 'weight', 1000,   'system', '1公斤=1000g');

-- 常用计数单位初始数据（用户可增删改）
INSERT INTO units (name, unit_type, source, remark) VALUES
    ('件', 'count', 'custom', ''),
    ('个', 'count', 'custom', ''),
    ('包', 'count', 'custom', ''),
    ('片', 'count', 'custom', ''),
    ('盒', 'count', 'custom', '');

CREATE TABLE IF NOT EXISTS categories (
    id         BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    name       VARCHAR(64)  NOT NULL UNIQUE COMMENT '分类名称',
    remark     VARCHAR(255) NOT NULL DEFAULT '' COMMENT '备注',
    created_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;
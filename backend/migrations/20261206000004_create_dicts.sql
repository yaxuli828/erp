-- 数据字典
CREATE TABLE IF NOT EXISTS dict_items (
    id         BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    dict_type  VARCHAR(64)  NOT NULL COMMENT '字典类型，如 unit/category',
    code       VARCHAR(64)  NOT NULL COMMENT '字典项编码',
    label      VARCHAR(255) NOT NULL COMMENT '字典项名称',
    sort_order INT          NOT NULL DEFAULT 0 COMMENT '排序',
    remark     VARCHAR(255) NOT NULL DEFAULT '' COMMENT '备注',
    created_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    UNIQUE KEY uk_type_code (dict_type, code)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;
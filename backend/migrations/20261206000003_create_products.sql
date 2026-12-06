-- 商品主数据
CREATE TABLE IF NOT EXISTS products (
    id             BIGINT        NOT NULL AUTO_INCREMENT PRIMARY KEY,
    code           VARCHAR(64)   NOT NULL UNIQUE COMMENT '商品编码',
    name           VARCHAR(255)  NOT NULL COMMENT '商品名称',
    unit           VARCHAR(32)   NOT NULL DEFAULT '' COMMENT '单位',
    spec           VARCHAR(255)  NOT NULL DEFAULT '' COMMENT '规格',
    category       VARCHAR(64)   NOT NULL DEFAULT '' COMMENT '分类',
    purchase_price DOUBLE        NOT NULL DEFAULT 0 COMMENT '进价',
    sale_price     DOUBLE        NOT NULL DEFAULT 0 COMMENT '售价',
    status         ENUM('active', 'inactive') NOT NULL DEFAULT 'active' COMMENT '状态',
    remark         TEXT          NULL COMMENT '备注',
    created_at     DATETIME      NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at     DATETIME      NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;
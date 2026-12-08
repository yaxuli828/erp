-- 批次属性模版（商品主数据 → 批次属性模版）
-- 模版 = 名称 + 可自由定义的属性清单（短文本/多行文本/枚举单选/图片/视频），供后续批次登记功能引用
-- 绑定关系：一个模版可绑定多个商品，一个商品最多绑定一个模版（batch_product_templates.product_id UNIQUE）
CREATE TABLE IF NOT EXISTS batch_templates (
    id         BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    name       VARCHAR(64)  NOT NULL UNIQUE COMMENT '模版名称',
    remark     VARCHAR(255) NOT NULL DEFAULT '' COMMENT '备注',
    created_by VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '建立人',
    updated_by VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '修改人',
    created_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS batch_template_attrs (
    id            BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    template_id   BIGINT       NOT NULL COMMENT '所属模版',
    name          VARCHAR(64)  NOT NULL COMMENT '属性名',
    attr_type     ENUM('text', 'textarea', 'enum', 'image', 'video') NOT NULL COMMENT '短文本/多行文本/枚举单选/图片/视频',
    is_required   TINYINT(1)   NOT NULL DEFAULT 0 COMMENT '是否必填',
    default_value VARCHAR(255) NULL COMMENT '默认值（枚举类型存候选值）',
    sort_order    INT          NOT NULL DEFAULT 0 COMMENT '手动排序序号',
    UNIQUE KEY uq_btattr_name (template_id, name),
    KEY idx_btattr_tpl (template_id),
    CONSTRAINT fk_btattr_tpl FOREIGN KEY (template_id) REFERENCES batch_templates (id) ON DELETE CASCADE
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS batch_template_attr_options (
    id           BIGINT      NOT NULL AUTO_INCREMENT PRIMARY KEY,
    attr_id      BIGINT      NOT NULL COMMENT '所属属性',
    option_value VARCHAR(64) NOT NULL COMMENT '枚举候选值',
    sort_order   INT         NOT NULL DEFAULT 0 COMMENT '候选值顺序',
    UNIQUE KEY uq_btattr_option (attr_id, option_value),
    CONSTRAINT fk_btattr_option_attr FOREIGN KEY (attr_id) REFERENCES batch_template_attrs (id) ON DELETE CASCADE
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS batch_product_templates (
    id          BIGINT   NOT NULL AUTO_INCREMENT PRIMARY KEY,
    template_id BIGINT   NOT NULL COMMENT '模版',
    product_id  BIGINT   NOT NULL COMMENT '商品（UNIQUE：一个商品仅能绑定一个模版）',
    created_at  DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE KEY uq_bpt_product (product_id),
    KEY idx_bpt_tpl (template_id),
    CONSTRAINT fk_bpt_tpl FOREIGN KEY (template_id) REFERENCES batch_templates (id) ON DELETE CASCADE,
    CONSTRAINT fk_bpt_product FOREIGN KEY (product_id) REFERENCES products (id) ON DELETE CASCADE
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- 权限点：菜单挂「商品主数据」下，按钮/数据权限挂菜单下（遵循 README 权限同步约定）
INSERT IGNORE INTO permissions (code, type, name, parent_code, sort_order) VALUES
    ('menu:batch_template',           'menu',   '批次模版',     'menu:products',     4),
    ('btn:batch_template:create',     'button', '新建模版',     'menu:batch_template', 1),
    ('btn:batch_template:update',     'button', '编辑模版',     'menu:batch_template', 2),
    ('btn:batch_template:delete',     'button', '删除模版',     'menu:batch_template', 3),
    ('btn:batch_template:bind',       'button', '绑定商品',     'menu:batch_template', 4),
    ('data:batch_template:all',       'data',   '模版数据-全部', 'menu:batch_template', 11),
    ('data:batch_template:own',       'data',   '模版数据-仅本人', 'menu:batch_template', 12);
-- 分类维护：三级分类树
CREATE TABLE IF NOT EXISTS categories (
    id         BIGINT      NOT NULL AUTO_INCREMENT PRIMARY KEY,
    name       VARCHAR(64) NOT NULL COMMENT '分类名称',
    level      INT         NOT NULL COMMENT '层级 1/2/3',
    parent_id  BIGINT      NULL COMMENT '上级分类',
    created_by VARCHAR(64) NOT NULL DEFAULT '' COMMENT '建立人',
    updated_by VARCHAR(64) NOT NULL DEFAULT '' COMMENT '修改人',
    created_at DATETIME    NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME    NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    KEY idx_parent (parent_id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- 权限点同步注册
INSERT IGNORE INTO permissions (code, type, name, parent_code, sort_order) VALUES
    ('menu:categories',         'menu',   '分类维护', 'menu:products', 2),
    ('btn:categories:create',   'button', '新建分类', 'menu:categories', 1),
    ('btn:categories:update',   'button', '改名分类', 'menu:categories', 2),
    ('btn:categories:delete',   'button', '删除分类', 'menu:categories', 3);

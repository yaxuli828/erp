-- 商品维护：删除商品权限点
INSERT IGNORE INTO permissions (code, type, name, parent_code, sort_order) VALUES
    ('btn:maintenance:delete', 'button', '删除商品', 'menu:maintenance', 6);
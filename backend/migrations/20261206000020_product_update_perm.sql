-- 商品维护：编辑商品权限点
INSERT IGNORE INTO permissions (code, type, name, parent_code, sort_order) VALUES
    ('btn:maintenance:update', 'button', '编辑商品', 'menu:maintenance', 5);
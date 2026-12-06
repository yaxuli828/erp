-- 权限点细化：单位页控件按钮 + 列级可见性（数据权限）
INSERT IGNORE INTO permissions (code, type, name, parent_code, sort_order) VALUES
    ('btn:units:search', 'button', '搜索（输入框与按钮）', 'menu:units', 4),
    ('btn:units:cols',   'button', '列设置', 'menu:units', 5),
    ('btn:units:pager',  'button', '分页控件', 'menu:units', 6),
    ('data:units:col:name',       'data', '单位名称', 'menu:units', 11),
    ('data:units:col:unit_type',  'data', '类型', 'menu:units', 12),
    ('data:units:col:source',     'data', '来源', 'menu:units', 13),
    ('data:units:col:alias',      'data', '别名', 'menu:units', 14),
    ('data:units:col:created_by', 'data', '建立人', 'menu:units', 15),
    ('data:units:col:created_at', 'data', '建立时间', 'menu:units', 16),
    ('data:units:col:updated_by', 'data', '修改人', 'menu:units', 17),
    ('data:units:col:updated_at', 'data', '最后修改时间', 'menu:units', 18);

-- operator 角色默认获得全部列可见（保持原有行为）
INSERT IGNORE INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.code = 'operator' AND p.code LIKE 'data:units:col:%';
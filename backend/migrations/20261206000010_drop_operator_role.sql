-- 系统内置角色仅保留超级管理员：删除内置操作员角色及其授权
DELETE FROM role_permissions WHERE role_id IN (SELECT id FROM roles WHERE code = 'operator');
DELETE FROM user_roles WHERE role_id IN (SELECT id FROM roles WHERE code = 'operator');
DELETE FROM roles WHERE code = 'operator';

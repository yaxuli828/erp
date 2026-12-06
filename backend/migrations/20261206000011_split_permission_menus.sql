-- 用户/角色表补充审计字段；权限管理拆分二级菜单权限点
ALTER TABLE users
    ADD COLUMN created_by VARCHAR(64) NOT NULL DEFAULT '' COMMENT '建立人' AFTER role,
    ADD COLUMN updated_by VARCHAR(64) NOT NULL DEFAULT '' COMMENT '修改人' AFTER created_by;
ALTER TABLE roles
    ADD COLUMN created_by VARCHAR(64) NOT NULL DEFAULT '' COMMENT '建立人' AFTER remark,
    ADD COLUMN updated_by VARCHAR(64) NOT NULL DEFAULT '' COMMENT '修改人' AFTER created_by;
UPDATE users SET created_by = username, updated_by = username WHERE created_by = '';
UPDATE roles SET created_by = 'system', updated_by = 'system' WHERE created_by = '';
INSERT IGNORE INTO permissions (code, type, name, parent_code, sort_order) VALUES
    ('menu:permission:users', 'menu', '用户管理', 'menu:permission', 1),
    ('menu:permission:roles', 'menu', '角色管理', 'menu:permission', 2);

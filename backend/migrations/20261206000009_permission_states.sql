-- 权限三态：role_permissions 增加 state（allow=有权 / deny=禁止；无记录=无权）
-- 多角色合并规则：任一角色 deny → 无权；否则任一角色 allow → 有权；否则无权
ALTER TABLE role_permissions
    ADD COLUMN state ENUM('allow', 'deny') NOT NULL DEFAULT 'allow' COMMENT '有权/禁止' AFTER permission_id;
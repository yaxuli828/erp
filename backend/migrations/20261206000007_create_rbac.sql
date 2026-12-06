-- RBAC 权限模型
CREATE TABLE IF NOT EXISTS roles (
    id         BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    code       VARCHAR(64)  NOT NULL UNIQUE COMMENT '角色编码',
    name       VARCHAR(64)  NOT NULL COMMENT '角色名称',
    remark     VARCHAR(255) NOT NULL DEFAULT '' COMMENT '备注',
    is_system  TINYINT(1)   NOT NULL DEFAULT 0 COMMENT '系统内置角色不可删除',
    created_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS permissions (
    id          BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    code        VARCHAR(128) NOT NULL UNIQUE COMMENT '权限编码',
    type        ENUM('menu', 'button', 'data') NOT NULL COMMENT '菜单/按钮/数据权限',
    name        VARCHAR(64)  NOT NULL COMMENT '权限名称',
    parent_code VARCHAR(128) NULL COMMENT '父权限编码（菜单层级）',
    remark      VARCHAR(255) NOT NULL DEFAULT '' COMMENT '备注',
    sort_order  INT          NOT NULL DEFAULT 0 COMMENT '排序'
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS user_roles (
    id      BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id BIGINT NOT NULL,
    role_id BIGINT NOT NULL,
    UNIQUE KEY uk_user_role (user_id, role_id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS role_permissions (
    id            BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    role_id       BIGINT NOT NULL,
    permission_id BIGINT NOT NULL,
    UNIQUE KEY uk_role_perm (role_id, permission_id)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci;

-- 内置角色
INSERT INTO roles (code, name, remark, is_system) VALUES
    ('admin', '系统管理员', '拥有全部权限', 1),
    ('operator', '操作员', '日常操作角色', 1);

-- 权限目录
INSERT INTO permissions (code, type, name, parent_code, sort_order) VALUES
    ('menu:dashboard',  'menu', '仪表盘',     NULL,           1),
    ('menu:products',   'menu', '商品主数据', NULL,           2),
    ('menu:units',      'menu', '单位维护',   'menu:products', 1),
    ('menu:permission', 'menu', '权限管理',   NULL,           3),
    ('btn:units:create',   'button', '新建单位', 'menu:units', 1),
    ('btn:units:update',   'button', '编辑单位', 'menu:units', 2),
    ('btn:units:delete',   'button', '删除单位', 'menu:units', 3),
    ('btn:permission:create', 'button', '新建用户/角色', 'menu:permission', 1),
    ('btn:permission:update', 'button', '编辑用户/角色', 'menu:permission', 2),
    ('btn:permission:delete', 'button', '删除用户/角色', 'menu:permission', 3),
    ('data:units:all',  'data', '单位数据-全部', 'menu:units', 1),
    ('data:units:own',  'data', '单位数据-仅本人', 'menu:units', 2);

-- operator 默认权限：看仪表盘/单位（仅本人数据），无按钮权限
INSERT INTO role_permissions (role_id, permission_id)
SELECT r.id, p.id FROM roles r, permissions p
WHERE r.code = 'operator'
  AND p.code IN ('menu:dashboard', 'menu:products', 'menu:units', 'data:units:own');

-- 现有用户绑定 admin 角色
INSERT INTO user_roles (user_id, role_id)
SELECT u.id, r.id FROM users u, roles r WHERE r.code = 'admin'
  AND NOT EXISTS (SELECT 1 FROM user_roles ur WHERE ur.user_id = u.id);
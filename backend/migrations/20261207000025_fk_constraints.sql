-- 外键约束：user_roles / role_permissions / product_barcodes 的引用完整性
-- 幂等：先清理历史孤儿行，再按 information_schema 判断是否已存在约束

-- 清理孤儿行（历史脏数据会导致加外键失败）
DELETE ur FROM user_roles ur LEFT JOIN users u ON u.id = ur.user_id WHERE u.id IS NULL;
DELETE ur FROM user_roles ur LEFT JOIN roles r ON r.id = ur.role_id WHERE r.id IS NULL;
DELETE rp FROM role_permissions rp LEFT JOIN roles r ON r.id = rp.role_id WHERE r.id IS NULL;
DELETE rp FROM role_permissions rp LEFT JOIN permissions p ON p.id = rp.permission_id WHERE p.id IS NULL;
DELETE pb FROM product_barcodes pb LEFT JOIN products p ON p.id = pb.product_id WHERE p.id IS NULL;

-- user_roles → users / roles（用户或角色删除时级联清理分配关系）
SET @x := (SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS
    WHERE table_schema = DATABASE() AND table_name = 'user_roles' AND constraint_name = 'fk_user_roles_user');
SET @ddl := IF(@x = 0,
    'ALTER TABLE user_roles ADD CONSTRAINT fk_user_roles_user FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @x := (SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS
    WHERE table_schema = DATABASE() AND table_name = 'user_roles' AND constraint_name = 'fk_user_roles_role');
SET @ddl := IF(@x = 0,
    'ALTER TABLE user_roles ADD CONSTRAINT fk_user_roles_role FOREIGN KEY (role_id) REFERENCES roles (id) ON DELETE CASCADE',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

-- role_permissions → roles / permissions（角色或权限删除时级联清理映射）
SET @x := (SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS
    WHERE table_schema = DATABASE() AND table_name = 'role_permissions' AND constraint_name = 'fk_role_perms_role');
SET @ddl := IF(@x = 0,
    'ALTER TABLE role_permissions ADD CONSTRAINT fk_role_perms_role FOREIGN KEY (role_id) REFERENCES roles (id) ON DELETE CASCADE',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

SET @x := (SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS
    WHERE table_schema = DATABASE() AND table_name = 'role_permissions' AND constraint_name = 'fk_role_perms_perm');
SET @ddl := IF(@x = 0,
    'ALTER TABLE role_permissions ADD CONSTRAINT fk_role_perms_perm FOREIGN KEY (permission_id) REFERENCES permissions (id) ON DELETE CASCADE',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;

-- product_barcodes → products（商品删除时级联清理条码）
SET @x := (SELECT COUNT(*) FROM information_schema.TABLE_CONSTRAINTS
    WHERE table_schema = DATABASE() AND table_name = 'product_barcodes' AND constraint_name = 'fk_pb_product');
SET @ddl := IF(@x = 0,
    'ALTER TABLE product_barcodes ADD CONSTRAINT fk_pb_product FOREIGN KEY (product_id) REFERENCES products (id) ON DELETE CASCADE',
    'DO 0');
PREPARE stmt FROM @ddl; EXECUTE stmt; DEALLOCATE PREPARE stmt;
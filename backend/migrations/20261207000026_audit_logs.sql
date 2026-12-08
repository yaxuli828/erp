-- 审计日志：记录改密码、删除用户、导入等敏感操作
-- 幂等：CREATE TABLE IF NOT EXISTS
CREATE TABLE IF NOT EXISTS audit_logs (
    id         BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
    actor      VARCHAR(64)  NOT NULL COMMENT '操作人用户名',
    action     VARCHAR(64)  NOT NULL COMMENT '操作类型，如 user.delete / user.password / user.import',
    target     VARCHAR(128) NOT NULL DEFAULT '' COMMENT '操作对象（用户名/资源名等）',
    detail     VARCHAR(512) NOT NULL DEFAULT '' COMMENT '附加信息',
    created_at DATETIME     NOT NULL DEFAULT CURRENT_TIMESTAMP,
    KEY idx_audit_created (created_at),
    KEY idx_audit_actor (actor)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_unicode_ci COMMENT = '审计日志';
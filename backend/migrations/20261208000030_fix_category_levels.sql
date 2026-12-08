-- 修复分类 level 与实际层级不一致（幂等）
-- 背景：迁移 29 把悬空 parent_id 的子分类重映射到 MIN(id) 时未同步 level，
-- 可能出现 level 与新父级深度不一致（影响后端"最多三级"校验与前端组树）。
-- 约定：level 恒等于父级 level + 1，顶级为 1；系统最多三级分类。

-- 用派生表包裹避免 MySQL 1093（UPDATE 目标表不得出现在子查询中）
UPDATE categories c
JOIN (
    SELECT c2.id AS cid,
           CASE WHEN c2.parent_id IS NULL THEN 1
                WHEN pp.id IS NULL THEN 2
                ELSE 3 END AS want_level
    FROM categories c2
    LEFT JOIN categories p ON p.id = c2.parent_id
    LEFT JOIN categories pp ON pp.id = p.parent_id
) t ON t.cid = c.id
SET c.level = t.want_level
WHERE c.level <> t.want_level;
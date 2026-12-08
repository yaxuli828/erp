-- 修复迁移 27 分类去重留下的悬空引用
-- 背景：27 对同级同名分类去重时保留最小 id、删除其余行，但 categories.parent_id
-- 与 products.category_id 均无外键，被删分类的引用未重映射 → 子分类/商品悬空。
-- 本迁移清理悬空引用，保证引用完整性（幂等）。
-- 注：去重已删除的行无法恢复原归属；商品若重映射到存活分类会撞 (name, category_id)
-- 唯一键（说明与存活分类下商品同名），故悬空商品按孤儿数据删除。

-- 1) 子分类：parent_id 指向已不存在的分类 → 重映射到最小有效分类 id
--    （MySQL 不允许 UPDATE 目标表出现在子查询 FROM 中，用派生表包裹规避 1093）
UPDATE categories c
LEFT JOIN categories p ON p.id = c.parent_id
LEFT JOIN (SELECT MIN(id) AS min_id FROM categories) m ON 1 = 1
SET c.parent_id = m.min_id
WHERE c.parent_id IS NOT NULL AND p.id IS NULL;

-- 2) 商品：category_id 指向已不存在的分类 → 视为孤儿数据删除（含其条码）
DELETE pb FROM product_barcodes pb
JOIN products pr ON pr.id = pb.product_id
LEFT JOIN categories c ON c.id = pr.category_id
WHERE c.id IS NULL;

DELETE pr FROM products pr
LEFT JOIN categories c ON c.id = pr.category_id
WHERE c.id IS NULL;
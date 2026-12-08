-- 商品表新增品牌字段（可选文本，同规格的处理方式）
ALTER TABLE products ADD COLUMN brand VARCHAR(128) NOT NULL DEFAULT '' COMMENT '品牌' AFTER spec;
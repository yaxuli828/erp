# category-management 分类管理

## Purpose

三级商品分类树维护：层级约束、同级同名查重、删除保护（子分类/商品引用）、Excel 导入。对应后端 `backend/src/routes/categories.rs`，前端 `routes/(app)/products/categories` 页。

## Requirements

### Requirement: 三级层级
系统 SHALL 限制分类最多三级：创建时 level 由上级推导（无上级=1，上级 level+1）；上级 level≥3 时返回 400「最多支持三级分类」。商品只能挂在三级分类下。

#### Scenario: 四级创建被拒
- **WHEN** 在三级分类下创建子分类
- **THEN** 返回 400

### Requirement: 同级同名查重
系统 SHALL 以生成列 `parent_key=COALESCE(parent_id,0)` + 唯一键 `uq_categories_name_parent(name,parent_key)` 保证同级不重名；创建/改名时应用层先查（`parent_id <=> ?` NULL 安全）返回 400「同级下已存在同名分类」，跨层级同名允许。

#### Scenario: 改名撞同级
- **WHEN** 改名后与同级既有分类同名
- **THEN** 返回 400；不同层级下同名可共存

### Requirement: 分类不支持移动
系统 SHALL 规定更新分类仅可改名，忽略请求体 parent_id、以库中真实 parent_id 查重（不支持移动层级）。

#### Scenario: 请求携带 parent_id
- **WHEN** PUT 请求体含 parent_id
- **THEN** 被忽略，父级不变

### Requirement: 删除保护
系统 SHALL 在删除前（事务内 `FOR UPDATE` 锁本行）检查：有子分类 → 400「请先删除子分类」；被商品引用（`products.category_id` 无外键，应用层检查）→ 400「该分类下还有商品，不可删除」；通过则删除返回 204。

#### Scenario: 非空分类删除
- **WHEN** 删除有子分类或挂有商品的分类
- **THEN** 返回对应 400 文案

### Requirement: 创建并发防护
系统 SHALL 在创建分类时事务内 `FOR UPDATE` 锁上级行，防上级被并发删除产生悬空 parent_id（该列无外键）。

#### Scenario: 并发删除上级
- **WHEN** 创建子分类与删除上级并发
- **THEN** 串行化，后到的删除因引用检查失败

### Requirement: Excel 导入
系统 SHALL 提供 `POST /api/categories/import`（≤10MB）：`{items:[{name,parent?}]}`，parent 按名称（小写归一）解析——不存在或名称不唯一按行失败；上级 level≥3 报「最多支持三级分类」；文件内 `name|parent` 去重；新分类即时加入名称索引供后续行引用；整体事务。前端表头须识别「名称/name」「上级分类/parent」，文件内重复=错误、库内已存在=警告跳过。

#### Scenario: 导入引用新分类
- **WHEN** 某行的 parent 引用了本文件前面行刚创建的分类
- **THEN** 解析成功（名称索引即时更新）

### Requirement: 按分类过滤商品含后代
系统 SHALL 在商品列表按 `category_id` 过滤时包含全部后代分类（三层嵌套子查询覆盖三级树）。

#### Scenario: 选中一级分类
- **WHEN** 商品列表传一级分类 id
- **THEN** 返回该分类及其所有子孙分类下的商品
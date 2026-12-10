# batch-template 批次属性模版

## Purpose

批次属性模版：模版与属性定义（短文本/多行文本/枚举/图片/视频）、商品绑定（一品一模版）。对应后端 `backend/src/routes/batch_templates.rs`，前端 `routes/(app)/products/batch-templates` 页、`lib/ProductPickerModal.svelte`。

## Requirements

### Requirement: 模版 CRUD
系统 SHALL 提供 `GET/POST/PUT/DELETE /api/batch-templates`（门控 `menu:batch_template` + `btn:batch_template:{create,update,delete}`）；名称唯一 ≤64、remark ≤255；数据范围 `data:batch_template:{all,own,none}`（none 返回空数组）；更新/删除 `FOR UPDATE` 锁模版自身行。

#### Scenario: 名称重复
- **WHEN** 创建同名模版
- **THEN** 返回 400

### Requirement: 写接口数据范围校验
系统 SHALL 在单模版读/写接口（`GET/PUT/DELETE /{id}`、`GET/PUT /{id}/products`）执行与列表一致的数据范围校验：scope=none 或 scope=own 且模版 `created_by` 非当前用户时返回 404「模版不存在」（不泄漏存在性）；admin（`data:batch_template:all` 或 admin 角色）恒可见。权限校验先于数据范围校验（403 优先于 404）。

#### Scenario: own 范围访问他人模版
- **WHEN** 仅授 `data:batch_template:own` 的用户 GET/PUT/DELETE 他人模版
- **THEN** 返回 404「模版不存在」，不返回模版任何字段

#### Scenario: none 范围写接口
- **WHEN** 无 `data:batch_template:*` 范围权限（且非 admin）的用户调用写接口
- **THEN** 返回 404「模版不存在」

### Requirement: 属性定义校验
系统 SHALL 以 `validate_attrs` 校验属性：属性名 ≤64 且大小写归一去重；类型限 text/textarea/enum/image/video；enum ≥1 候选值；默认值 ≤255、image/video 禁默认值、enum 默认值须命中候选。

#### Scenario: 非法默认值
- **WHEN** enum 属性默认值不在候选值中
- **THEN** 返回 400

### Requirement: 一品一模版绑定
系统 SHALL 以 `batch_product_templates`（`product_id` UNIQUE）保证一个商品仅能绑定一个模版；绑定接口 `GET/PUT /{id}/products`：GET 返回商品候选（LEFT JOIN 带 `bound_template_id`），PUT 全量设置绑定（`INSERT IGNORE` + 回查 COUNT，唯一键兜底并发）。

#### Scenario: 已绑其他模版的商品
- **WHEN** 打开绑定选择器，商品已绑定其他模版
- **THEN** 该商品复选框禁用并提示「已绑定其他模版」（disabledIds），只能改绑或解绑后操作

### Requirement: 前端绑定交互
前端 SHALL 用公共组件 ProductPickerModal 绑定商品：`bound_template_id !== 当前模版id` 的商品进 disabledIds；确定后 PUT 全量保存；详情加载失败时禁保存（防全量替换误清空）；复制模版加「副本」后缀且不复制绑定。

#### Scenario: 详情加载失败
- **WHEN** 绑定弹窗详情接口失败
- **THEN** 保存按钮禁用，避免误发全量替换请求

### Requirement: 无 Excel 导入导出
本模块 SHALL NOT 提供 Excel 导入/导出能力（需求明确未选）；Excel 能力仅存在于 units/categories/users。

#### Scenario: 批次模版页操作
- **WHEN** 用户进入批次模版页
- **THEN** 仅有 CRUD 与绑定商品操作，无导入/导出按钮
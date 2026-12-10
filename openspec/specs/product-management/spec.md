# product-management 商品管理

## Purpose

商品主数据维护：编码自动生成、三级分类挂载、条码（主条码=基本单位、附加条码=一品多码）、多单位转换链、品牌字段。对应后端 `backend/src/routes/products.rs`，前端 `routes/(app)/products/maintenance` 页、`lib/CategoryTreeSelect.svelte`、`lib/ProductPickerModal.svelte`。

## 领域语义（约定，勿违）

- **主条码 = 基本单位的条码**：商品的基本单位（如「听」）是计量与条码的锚点，主条码即该单位的条码（例：可口可乐 330ml 基本单位「听」，主条码为单听条码）。
- **附加条码 = 一品多码**：同一商品因不同厂家/批次印刷的其它合法条码，与主条码同商品同单位，**不是上级包装码**；箱/条等上级包装只存在于多单位转换链。
- 条码不关联单位字段；`product_barcodes` 与 `product_units` 两张表独立。

## Requirements

### Requirement: 商品编码自动生成
系统 SHALL 以 `SP+10 位零填充序号` 生成商品编码，经 `product_code_seq` 单行 `UPDATE ... LAST_INSERT_ID(n+1)` 原子取号（非 MAX+1，防并发竞态），`uq_products_code` 唯一。

#### Scenario: 并发创建
- **WHEN** 两个创建请求并发
- **THEN** 编码由原子取号保证不重复

### Requirement: 创建商品
系统 SHALL 提供 `POST /api/products`（类型权限分设 `btn:maintenance:create_weight/count`）：name 非空；unit 必填且单位存在、unit_type 须匹配 product_type（400「单位与商品类型不匹配」）；category_id 必须为三级分类（事务内 `FOR UPDATE` 锁分类行；不存在 404、非三级 400「商品只能挂在三级分类下」）；同分类同名查重 400（`uq_products_name_cat` 兜底）；brand 可选。

#### Scenario: 单位类型不匹配
- **WHEN** 计重商品的单位选了计数单位
- **THEN** 返回 400

### Requirement: 条码归一化与全局唯一
系统 SHALL 维护 `product_barcodes(product_id, barcode, is_primary)`：barcode 全局唯一（跨商品查重 400「已被其他商品使用」+ `uq_products_barcode` 兜底）；`normalize_barcodes` 去空/trim/商品内重复 400「条码重复」；无主条码时第一条附加条码自动升为主（is_primary=1）。

#### Scenario: 主条码留空
- **WHEN** 创建时主条码为空但填了附加条码
- **THEN** 第一条附加条码自动成为主条码

### Requirement: 多单位转换链
系统 SHALL 支持 `multi_unit` 开关 + `product_units` 转换链（源单位由链位置推导：首级=基本单位，后续=上一级目标；入参只给目标与数值）。校验规则：至少一级、整链单位不重复、源/目标单位存在且 `FOR UPDATE`；计重商品首级必须计重→计数（毛重>0、皮重≥0 可空默认 0、毛重>皮重、净重=毛−皮自动算）；**禁止计重→计重**（内置 base_rate 覆盖）；其余级及计数商品各级为计数→计数 qty>0。

#### Scenario: 计重二级链
- **WHEN** 计重商品配置 听→箱（24）
- **THEN** 首级 听 记录毛/皮/净重，次级 听→箱 记录 qty=24

### Requirement: 事务与锁序
系统 SHALL 在商品创建/更新单事务内按「分类→单位→商品自身行」锁序操作（与删除/改名路径一致防死锁）；更新时条码/转换链全删重插并锁商品自身行，防并发编辑产生多条 is_primary=1。update 不可改 product_type。删除先删条码再删商品（FK CASCADE 兜底）返回 204。

#### Scenario: 并发编辑
- **WHEN** 两个请求同时编辑同一商品条码
- **THEN** 后锁者串行执行，最终仅一条 is_primary=1

### Requirement: 搜索与分页
系统 SHALL 提供 `GET /api/products`：`q` 匹配 name LIKE / spec LIKE / EXISTS(条码 LIKE)；`category_id` 过滤含全部后代；分页 page_size≤500（非法 400），返回 `{items,total,page,page_size}`。

#### Scenario: 扫码搜索
- **WHEN** q 传任一商品的条码（主或附加）
- **THEN** 命中该商品（搜索覆盖全部条码）

### Requirement: 列表展示口径
前端 SHALL：列表条码列显示主条码 + `+N` 附加条码数；时间显示一律到分钟（`fmtDT`）；类型/多单位标签列居中；列宽按内容实测分配（条码显示齐全、人名列够四字中文）；左侧分类树固定 120px 内容宽。

#### Scenario: 附加条码计数
- **WHEN** 商品有 1 主条码 + 3 附加条码
- **THEN** 列表显示主条码及「+3」
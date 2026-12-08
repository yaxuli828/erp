# 商品多单位转换功能实施计划

## 摘要

商品维护模块新增「多单位」能力：商品可开启多单位开关，开启后配置一条单位转换链。
- **计重商品**（基本单位如 斤）：第一级为 计重单位→计数单位（斤→包），输入毛重、皮重，净重自动算（净重 = 毛重 − 皮重）；后续级为 计数→计数 的数量倍数（包→件 = N 件）。
- **计数商品**（基本单位如 听）：每级都是 计数→计数 的数量倍数（听→包 = 6 听，包→箱 = 4 包）。
- 所有单位必须从单位维护（units 表）中选择；**不允许 计重→计重 的转换**（units 已内置 base_rate 比例，`/api/units/convert` 已覆盖）。
- 转换链第一级的源单位固定为商品基本单位（用户已确认）；新增与编辑弹窗都可配置（用户已确认）；商品列表加「多单位」标识列（用户已确认）。

## 现状分析（调研结论）

- `units` 表（`backend/migrations/20261206000005_create_units_categories.sql`）：`unit_type ENUM('weight','count')`、`base_rate DOUBLE`（计重单位相对克 g 的换算率，内置 g/kg/T/两/斤/公斤）。单位维护页在 `frontend/src/routes/(app)/products/units/+page.svelte`，只能新建 count 单位。
- `products` 表按**单位名**（VARCHAR）引用单位；units 改名/删除有 products.unit 占用防护（`backend/src/routes/units.rs` L229-237、L258-301，FOR UPDATE 锁行）。
- 商品后端：`backend/src/routes/products.rs`（create L212-330、update L373-492，事务内 FOR UPDATE 锁分类/单位/商品行）；Node 契约镜像 `dev/api-server.js`（products GET L946、POST L973、`/{id}` 块 L1065-1170）。
- 前端商品页：`frontend/src/routes/(app)/products/maintenance/+page.svelte`。弹窗内已有「附加条码」可增删行模式（模板 L426-435/L470-479，样式 `.bc-group/.bc-row/.bc-add` L550-556），转换链编辑器复用此模式。单位下拉用 `Combobox`（unitsOk 时），数据来自 `/api/units`。
- 权限惯例：功能迁移文件内 `INSERT IGNORE INTO permissions`；前端 `session.can(code)`。
- 迁移惯例：文件名 `YYYYMMDDNNNNNN_snake_case.sql`（当前最大序号 32）；外键用 `information_schema` 判断 + `PREPARE/EXECUTE` 动态 DDL（参考 `20261207000025_fk_constraints.sql`）。
- 全库无任何多单位半成品，纯新增。

## 数据模型与校验规则（决策已定）

### 新迁移 `backend/migrations/20261209000033_product_multi_unit.sql`

1. products 加列（information_schema 判存在，仿 027/028 写法）：
   `multi_unit TINYINT(1) NOT NULL DEFAULT 0 COMMENT '是否开启多单位' AFTER brand`
2. 新表 `product_units`（CREATE TABLE IF NOT EXISTS，utf8mb4_unicode_ci）：
   - `id BIGINT AUTO_INCREMENT PK`
   - `product_id BIGINT NOT NULL`
   - `sort_order INT NOT NULL DEFAULT 0 COMMENT '链上级序，从 0 起'`
   - `from_unit VARCHAR(64) NOT NULL COMMENT '源单位名；首级恒为商品基本单位'`
   - `to_unit VARCHAR(64) NOT NULL COMMENT '目标单位名'`
   - `qty DECIMAL(16,4) NOT NULL COMMENT '数量倍数：1个to_unit = qty个from_unit'`
   - `gross_weight DECIMAL(16,4) NULL COMMENT '毛重（仅计重商品首级）'`
   - `tare_weight DECIMAL(16,4) NULL COMMENT '皮重（仅计重商品首级）'`
   - `net_weight DECIMAL(16,4) NULL COMMENT '净重=毛重-皮重（仅计重商品首级，存储冗余便于查询）'`
   - `created_by/updated_by VARCHAR(64)`、`created_at/updated_at DATETIME DEFAULT CURRENT_TIMESTAMP`
   - `UNIQUE KEY uq_pu_product_sort (product_id, sort_order)`
   - `KEY idx_pu_to_unit (to_unit)`
   - 外键（动态 DDL 仿 fk_constraints）：`fk_pu_product` → products ON DELETE CASCADE；`fk_pu_from_unit`、`fk_pu_to_unit` → units(name) ON DELETE RESTRICT（units.name 是 UNIQUE，可作 FK 目标）
3. 不加新权限码：多单位配置复用 `btn:maintenance:update`（编辑）/ `btn:maintenance:create_weight|create_count`（新增），与商品本体同权限，避免权限膨胀。

### 转换链校验规则（Rust 与 Node 两端一致）

设 `multi_unit = true` 且 units 数组非空（链长 L ≥ 1）：
1. 首级（sort_order=0）：`from_unit` 必须等于商品基本单位 `unit`（前端自动带入，后端强校验）。
2. 链式连续：第 i 级 `from_unit` == 第 i-1 级 `to_unit`。
3. 单位不重复：整条链（基本单位 + 各级 to_unit）不得有重复单位。
4. 单位存在性：每个 from/to 单位都必须在 units 表中存在（事务内 FOR UPDATE 锁单位行，与现有 units 占用防护同口径）。
5. **计重商品**：
   - 首级：from 必须计重、to 必须计数（禁止 计重→计重，报 400「计重单位之间已有内置换算比例，无需建立转换」）；`gross_weight > 0`、`tare_weight > 0`、`gross_weight > tare_weight`；`net_weight` 由后端计算存储；`qty` 此级忽略（存 0 或忽略入参）。
   - 第 i≥1 级：from/to 都必须计数；`qty > 0`。
6. **计数商品**：每级 from/to 都必须计数；`qty > 0`。
7. `multi_unit = false` 或 units 为空：忽略/清空该商品的转换链（DELETE 后不插入）。

## 改动清单

### 1. 数据库迁移
- 新建 `backend/migrations/20261209000033_product_multi_unit.sql`（见上）。
- 应用：`sh dev/replay-migrations.sh -- docker exec -i erp-mysql mysql -uroot -proot erp`

### 2. Rust 后端 `backend/src/routes/products.rs`
- `Product` struct：加 `pub multi_unit: bool`、`pub units_count: i64`（列表用）。
- 新 struct `ProductUnitOut { from_unit, to_unit, qty, gross_weight, tare_weight, net_weight, sort_order }`（详情用，serde 序列化，Decimal 转 f64 输出）。
- `SELECT_ALL`：加 `p.multi_unit` 与 `(SELECT COUNT(*) FROM product_units pu WHERE pu.product_id = p.id) AS units_count`。
- `ProductInput`：加 `#[serde(default)] pub multi_unit: Option<bool>`、`#[serde(default)] pub units: Option<Vec<UnitInput>>`，其中 `UnitInput { to_unit: String, #[serde(default)] qty: Option<f64>, #[serde(default)] gross_weight: Option<f64>, #[serde(default)] tare_weight: Option<f64> }`。
- 新私有函数 `validate_unit_chain(tx, product_type, base_unit, &units) -> AppResult<Vec<(i64 sort, String from, String to, f64 qty, Option<f64> gross, Option<f64> tare, Option<f64> net)>>`：按上面规则 1-6 校验并归一化（计重首级算 net_weight），单位存在性在事务内 FOR UPDATE 查询。
- `create`：解析/校验 multi_unit 与 units → 事务内（锁分类、基本单位之后）校验转换链并 FOR UPDATE 锁所有涉及单位 → INSERT products 带 multi_unit → 按序 INSERT product_units。
- `update`：同 create；事务内先 DELETE 该商品 product_units 再按新链插入（multi_unit=false 或空链则只删不插）。
- `get_one`：`ProductDetail` 加 `pub units: Vec<ProductUnitOut>`（按 sort_order 查 product_units）。
- 列表/详情回包都含 multi_unit 与 units_count；详情另含 units 数组。

### 3. Node 契约镜像 `dev/api-server.js`
- `PROD_SELECT`：加 `p.multi_unit` 与 units_count 子查询（与 Rust 逐字段一致）。
- POST `/api/products`（L973+）与 PUT `/api/products/{id}`（L1065+ 块）：解析 body.multi_unit/body.units，事务内按相同规则校验（FOR UPDATE 锁单位行）、写 products.multi_unit、重写 product_units 链。校验文案与 Rust 一致。
- GET `/api/products/{id}`：回包含 units 数组（查 product_units ORDER BY sort_order）。
- 抽一个共享函数 `validateUnitChain(conn, type, baseUnit, units)` 供 POST/PUT 复用（Node 端内部复用即可）。

### 4. 前端 `frontend/src/routes/(app)/products/maintenance/+page.svelte`
- 状态：`addForm/editForm` 加 `multi_unit: false`、`convRows: []`（行结构 `{ to_unit: '', qty: '', gross: '', tare: '' }`）。
- 弹窗 UI（新增与编辑一致，弹窗加宽至 760px，上下结构）：
  - 上半区 `.form-grid` 两列横排字段：名称|分类、基本单位|规格、品牌|主条码；附加条码 `.bc-group` 全宽在其下（编辑弹窗商品类型 tag 行放网格上方）。
  - 「开启多单位」checkbox 与「基本单位 *」标签同行、列右缘对齐（`.grid-cell .unit-head`），输入框占满下方；勾选后显示 `.conv-panel` 转换链面板：
    - 头部行：左侧标题说明，右侧「+ 添加转换」按钮 push 行（仿列表页右上角操作风格）。
    - 下方 `.conv-table` 列表式表格，表头列：基本单位|数量|目标单位|毛重|皮重|净重|操作（数量列在基本单位与目标单位之间，表头带「1 个目标单位 = N 个基本单位」提示）。
    - 基本单位列只读（首级=商品基本单位，后续级=上一级 to_unit）；目标单位列 `Combobox`（计重商品首级/计数商品各级都过滤 count 单位，排除链中已用单位）。
    - 计重首级行：毛重/皮重输入 + 净重只读蓝字自动算（= 毛重−皮重，皮重留空按 0）；其他级行：数量输入；不适用单元格显示「-」。
    - 操作列「删除」按钮 splice；空态整行提示。
- 保存：saveAdd/saveEdit body 加 `multi_unit` 与 `units: convRows 映射 [{to_unit, qty|gross_weight|tare_weight}]`（multi_unit=false 时 units 传 []）。
- 编辑回显：openEdit 用详情返回的 units 数组还原 convRows（首级源=基本单位自动）。
- 列表：`PROD_COLUMNS` 加 `{ key: 'multi_unit', label: '多单位', width: '5%' }`（放「品牌」后），cell 渲染 是/否（tag 样式或文字）；其余列宽重新配平使总和仍为 96%（序号 4% + 96% = 100%），例如 名称 12→11、条码 9→8、建立时间 11→10、最后修改时间 12→11、品牌 5→4 等，保证合计 96%。
- 单位下拉数据：现有 `loadUnits()` 已拉全量 units，按 product_type 过滤即可，无需新请求。

### 5. 文档同步（低优先，可选）
- 若 `docs/wiki/04-Database.md`、`06-API.md` 存在 products/product_units 描述，补一句多单位说明（跟随仓库既有 wiki 维护惯例）。

## 假设与决策

- 多单位配置不需要独立权限码，复用商品现有增改权限（用户未要求独立权限）。
- `qty` 语义统一为「1 个目标单位 = qty 个源单位」；计重首级 qty 无意义（存 0）。
- 净重冗余存储（= 毛重 − 皮重），便于后续单据/库存直接取用。
- 单位按名引用（与 products.unit 一致），FK 用 units.name（UNIQUE 列）；units 改名/删除时 product_units 的 RESTRICT 外键会阻止，与现有 products.unit 占用防护口径一致（units.rs 已有占用检查，product_units 占用检查可后续补，本期 FK RESTRICT 兜底）。
- 转换链长度不限（≥1），但前端按行增删、后端按序校验，无递归深度问题。

## 验证步骤

1. `sh dev/replay-migrations.sh -- docker exec -i erp-mysql mysql -uroot -proot erp` 应用迁移；`docker exec erp-mysql mysql ... -e "SHOW COLUMNS FROM products LIKE 'multi_unit'; SHOW CREATE TABLE product_units\G"` 确认结构。
2. `cargo build`（backend）+ `npx vite build`（frontend）无错。
3. 重启后端：`kill $(lsof -nP -iTCP:8080 -sTCP:LISTEN -t)` 后 run_in_background 启动 `./target/debug/erp-backend`。
4. 浏览器端到端（admin/123456，vite 5173）：
   - 新增计重商品（基本单位 斤）开多单位：斤→包 毛重 10 皮重 1 包→件 = 2 件；保存后列表「多单位」列显示「是」；编辑回显链与净重 9。
   - 新增计数商品（基本单位 听）：听→包 = 6，包→箱 = 4；保存、编辑回显正确。
   - 负例：计重商品试图建 斤→公斤（计重→计重）被拦（前端下拉不提供 + 后端 400 文案）；单位重复被拦；毛重≤皮重被拦。
   - API 冒烟：POST/PUT 带 units 后 GET 详情 units 数组正确；multi_unit=false 时链被清空。
5. 清理测试数据，git 提交。
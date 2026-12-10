# unit-management 单位管理

## Purpose

计量单位维护：计重单位（系统内置，含相对克 base_rate）与计数单位（用户自定义）、别名、占用保护、单位换算与 Excel 导入。对应后端 `backend/src/routes/units.rs`，前端 `routes/(app)/products/units` 页、`lib/unitsImport.js`。

## Requirements

### Requirement: 内置计重单位
系统 SHALL 内置 6 个计重单位（g=1、kg=1000、T=1e6、两=50、斤=500、公斤=1000，base_rate 为相对克），`source='system'` 的单位不可修改/删除（403）、不可新增计重单位（400「计重单位由系统内置，不可新增」）。

#### Scenario: 修改内置单位
- **WHEN** 尝试更新或删除 source=system 的单位
- **THEN** 返回 403

### Requirement: 计数单位 CRUD
系统 SHALL 提供计数单位的增删改（门控 `btn:units:create/update/delete`）：name trim 非空 ≤64 字符且唯一（查重 + 唯一键 1062 兜底为 400）。

#### Scenario: 单位重名
- **WHEN** 新增已存在的单位名称
- **THEN** 返回 400「单位 X 已存在」

### Requirement: 单位别名
系统 SHALL 支持 alias（≤255）；新增/编辑/导入时别名留空默认落库为单位名称（三处统一口径，库中所有单位必有别名）。前端商品弹窗提供「按别名显示单位」开关：勾选后下拉与回显显示别名，存库值始终为单位名。

#### Scenario: 别名留空
- **WHEN** 新增单位未填别名
- **THEN** alias 落库等于 name

### Requirement: 占用保护
系统 SHALL 在改名/删除前检查 `products.unit` 引用：被引用则禁止改名（400，需先调整商品）与删除（400）。

#### Scenario: 事务内检查
- **WHEN** 更新/删除单位
- **THEN** 事务内先 `FOR UPDATE` 锁单位自身行（与商品创建/编辑锁单位行串行化），锁内重读并重做占用检查

### Requirement: 数据范围与列权限
系统 SHALL 按 `data:units:all|own|none` 控制列表数据范围（own 仅本人创建，none 空）；列可见性由 `data:units:col:<field>` 控制。

#### Scenario: own 范围
- **WHEN** 用户仅有 `data:units:own`
- **THEN** 列表仅返回本人创建的单位

### Requirement: 计重单位换算
系统 SHALL 提供 `GET /api/units/convert?from=&to=&qty=`：仅双方均有 base_rate（均计重）可换算，`result = qty*from_rate/to_rate` 保留 6 位小数；否则 400「仅计重单位之间可以转换」。

#### Scenario: 计数单位换算
- **WHEN** from/to 任一为计数单位
- **THEN** 返回 400

### Requirement: Excel 导入
系统 SHALL 提供 `POST /api/units/import`（≤10MB）：整体事务、逐行校验（名称必填 ≤64、别名 ≤255、大小写不敏感查重含文件内 seen 集合）；插入固定 `unit_type='count', base_rate=1, source='custom'`；死锁映射「系统繁忙，请稍后重试（本次导入已回滚）」。前端表头校验见 `unitsImport.js`（必填/文件内重复=错误、库内已存在=警告跳过）。

#### Scenario: 部分失败
- **WHEN** 部分行失败
- **THEN** 返回 `{total,created,failed[]}`，前端可下载失败数据
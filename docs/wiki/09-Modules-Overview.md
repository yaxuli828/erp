# 09 · 模块总览与开发地图

> 按模块精细化探索后的总索引。各模块的行为规格（Requirement + Scenario）见 `openspec/specs/<模块>/spec.md`，本页给全局地图、数据模型速查、测试体系与已知风险。

## 模块地图

```
+--------------------------- ERP ---------------------------+
|                                                            |
|  认证域                                                     |
|  +-------------+   +------------------+  +---------------+  |
|  | user-auth   |-->| user-management  |  | rbac          |  |
|  | 登录/JWT/   |   | 用户CRUD/导入/   |  | 三态权限/角色 |  |
|  | 限速/撤销   |   | 审计             |  | /合并规则     |  |
|  +-------------+   +------------------+  +---------------+  |
|                                                            |
|  商品主数据域                                                |
|  +----------------+  +-------------------+                 |
|  | unit-management|  | category-management|                |
|  | 计重内置/计数  |  | 三级树/删除保护    |                 |
|  | 自定义/别名    |  | /导入             |                 |
|  +-------+--------+  +---------+---------+                 |
|          |                     |                           |
|          v                     v                           |
|  +--------------------------------+  +-----------------+   |
|  | product-management             |  | batch-template  |   |
|  | 编码/条码(一品多码)/多单位链   |<--| 批次属性/一品   |   |
|  |                                |  | 一模版绑定      |   |
|  +--------------------------------+  +-----------------+   |
+------------------------------------------------------------+
```

| 模块 | 后端路由 | 前端页面 | 规格文档 |
|---|---|---|---|
| 认证 | `routes/auth.rs` | `login`、`lib/api.js`、`session.svelte.js` | [user-auth](../../openspec/specs/user-auth/spec.md) |
| 权限模型 | `routes/rbac.rs` | `roles` 页、`PermConfig` | [rbac](../../openspec/specs/rbac/spec.md) |
| 用户管理 | `routes/users.rs` | `users` 页 | [user-management](../../openspec/specs/user-management/spec.md) |
| 单位 | `routes/units.rs` | `products/units` 页 | [unit-management](../../openspec/specs/unit-management/spec.md) |
| 分类 | `routes/categories.rs` | `products/categories` 页 | [category-management](../../openspec/specs/category-management/spec.md) |
| 商品 | `routes/products.rs` | `products/maintenance` 页 | [product-management](../../openspec/specs/product-management/spec.md) |
| 批次模版 | `routes/batch_templates.rs` | `products/batch-templates` 页 | [batch-template](../../openspec/specs/batch-template/spec.md) |

## 数据模型速查（16 表 + 2 机制表）

- **权限**：users（token_version）、roles（is_system）、permissions（menu/button/data）、user_roles、role_permissions（state 三态，无记录=none）、audit_logs
- **商品域**：units（base_rate 相对克、source system/custom、alias）、categories（level≤3、parent_key 唯一键）、products（code uq、uq name+cat、brand、multi_unit）、product_barcodes（barcode 全局唯一、is_primary）、product_units（转换链）、product_code_seq（原子取号）
- **批次**：batch_templates、batch_template_attrs、batch_template_attr_options、batch_product_templates（product_id UNIQUE=一品一模版）
- **机制**：schema_migrations（replay-migrations.sh 回放，utf8mb4 强制）
- 无外键但应用层保证：`categories.parent_id`、`products.category_id`、`products.unit`（FOR UPDATE + 占用检查）

## 关键横切机制

- **锁**：`GET_LOCK('erp_admin_change')` 管理员互斥、`GET_LOCK('erp_bootstrap_register')` 注册串行；行级 FOR UPDATE 锁序「分类→单位→商品/模版自身行」防死锁。
- **分页约定**：不传 page/page_size 返回全量数组（旧行为），传则返回 `{items,total,page,page_size}`。
- **错误约定**：统一 `{error: msg}`；1062/1452→400、1213/1205→500 可重试提示、429 登录限速。
- **前端模式**：DataTable+Pager 列表、overlay+modal 弹窗、ImportModal Excel 三段式（校验→提交→失败回导）、`session.can()` 门控。
- **设计规范**：[DESIGN.md](../../DESIGN.md)（13px/32px 行高/#1677ff 主色/自定义下拉禁用原生 select）。

## 测试体系

| 套件 | 位置 | 覆盖 |
|---|---|---|
| 后端集成测试 | `backend/tests/rbac.rs` | 三态合并、admin 门控、JWT 吊销、分页、导入 |
| API 契约测试 | `dev/tests/run-tests.mjs`（独立库 erp_test） | health/auth/units/categories/products/users/roles/404 |
| 前端解析测试 | `frontend/tests/parse.test.mjs` | unitsImport 解析分支 |

## 已知风险与缺口（后续开发注意）

1. ~~**双后端镜像漂移**：`dev/api-server.js` 与 Rust 后端靠人工逐字段对齐，Rust 改动须手动同步 Node 版，无自动化契约校验。~~ **已缓解（2026-12-10 缺陷修复批次）**：Node 版已与 Rust 全量对齐（别名默认/错误文案/密码口径/422/分页严格整数/方法约束/bcrypt 异步/body 限体积/批次模版数据范围 404），契约测试补文案断言可拦截漂移；仍靠人工同步，无自动双端比对。
2. ~~**契约测试缺口**：无 batch-templates 覆盖、无 RBAC 细粒度门控覆盖、契约测试只打 Node 实现不打 Rust。~~ **已部分缓解（2026-12-10）**：契约测试补 batch-templates 数据范围/RBAC own 范围/token 吊销/分页/convert/多单位/文案断言用例（`dev/tests/run-tests.mjs`）；Rust 侧由 `backend/tests/`（rbac.rs、defects.rs）集成测试覆盖；仍不做双端同请求比对。
3. **无外键列**：categories.parent_id / products.category_id / products.unit 靠应用层 + 迁移 000029/000030 修数，新迁移涉及这些列须谨慎。
4. **多单位条码未分级**：条码不关联包装单位（口径：主条码=基本单位、附加=一品多码），若未来要「每包装层级独立条码」需改表结构。
5. **计重单位换算精度**：convert 保留 6 位小数，财务级精度场景需评估。
# 第二轮缺陷修复批次 1A 实施计划（高严重度 H1/H2/H3）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 消除第二轮全量扫描发现的 3 项高严重度缺陷：主写路径死锁环（H1）、单位删除/改名漏查多单位链引用（H2）、绑定弹窗二次打开勾选不重置且确认静默丢失（H3）。

**Architecture:** H1/H2 以 Rust 为基准修复并同步 dev/api-server.js（双端契约）；H3 为前端组件修复。每个任务独立提交、独立验证。

**Tech Stack:** Rust/Axum/SQLx（backend/）、Node http+mysql2（dev/api-server.js）、SvelteKit/Svelte 5（frontend/）

**Spec:** docs/superpowers/specs/2026-12-10-defect-fix-round2-design.md（批次 1A 节）

## Global Constraints

- 修 Rust 必须同步 dev/api-server.js（契约一致约定）。
- 不新增权限点、不改表结构（H2 占用检查用查询实现，不加外键）。
- 中文注释、中文提交信息；每 Task 完成即提交。
- 环境：node 需 `export PATH="$HOME/.local/node-v26.14.0-darwin-arm64/bin:$PATH"`；cargo 需 `export PATH="$HOME/.local/rust/bin:$HOME/.local/cargo-home/bin:$PATH"`。
- 集成测试需本地 MySQL（docker erp-mysql，127.0.0.1:3306 root/root，库 erp）；契约测试用 `MYSQL_BIN=/tmp/mysql-wrap.sh node dev/tests/run-tests.mjs`。

## Review Focus

- 多单位链单位被删除/改名 → 必须 400 友好提示，不再 500（Task 2 测试钉住）。
- 两条转换链单位顺序相反并发写入 → 不得死锁 500；锁顺序确定性（Task 1 以排序锁+注释钉住，并发冒烟可选）。
- 绑定弹窗未关时切换另一模版 → 勾选必须重置为新模版已绑商品；过期确认必须提示而非静默（Task 3 浏览器验证钉住）。
- 死锁（1213/1205）在主写路径 → 409「操作冲突，请重试」而非 500（Task 1 映射，Task 4 契约测试抽查）。

---

### Task 1: H1 主写路径死锁环（Rust）

**Files:**
- Modify: `backend/src/routes/products.rs`（validate_unit_chain :121-167 排序锁；create/update/remove 事务接死锁映射）
- Modify: `backend/src/routes/units.rs`（update :234、remove :290 占用检查去 FOR UPDATE）
- Modify: `backend/src/error.rs`（死锁 1213/1205 → 409 映射，或在各写路径显式映射——以 error.rs 现有结构为准）
- Test: `backend/tests/defects.rs`（追加 `unit_chain_lock_order` 与多单位链创建回归）

**Interfaces:**
- Consumes: `crate::routes::is_deadlock`（mod.rs:40，已存在）。
- Produces: 无新公共接口；死锁映射错误文案「操作冲突，请重试」（409）供 Task 4 契约测试断言。

- [ ] **Step 1: 写失败/回归测试**：`backend/tests/defects.rs` 追加 `unit_chain_lock_order`——创建计数单位 甲/乙/丙，建两个商品分别配链 甲→乙→丙 与 丙→乙→甲（多单位），两者都 200 创建成功（排序锁后任意顺序不死锁、链内容正确）；断言各自 `/api/products/{id}/units`（若无此端点则跳过回读，仅断言创建成功）。
- [ ] **Step 2: 运行**：`cargo test unit_chain_lock_order`。预期：当前顺序锁可能偶然通过（非确定性）；若通过则此测试为回归钉桩，继续 Step 3。
- [ ] **Step 3: 实现排序锁**：`validate_unit_chain` 在逐级校验前，先收集 `base_unit` + 所有 `to_unit`，去重后按字符串排序，逐个 `SELECT unit_type FROM units WHERE name = ? FOR UPDATE` 加锁（锁顺序确定性）；原逐级锁改为读已锁结果（或保留存在性/类型校验但不再重复加锁）。注释说明：统一锁序防与 units 改名/删除、其他商品链形成死锁环。
- [ ] **Step 4: 占用检查去锁**：`units.rs` update(:234) 与 remove(:290) 的 `SELECT id FROM products WHERE unit = ? ... FOR UPDATE` 去掉 `FOR UPDATE`（单位行锁已串行化"引用该单位的商品写入"，商品行锁多余且是死锁环的一环）；注释说明。
- [ ] **Step 5: 死锁映射**：products create/update/remove、units update/remove、batch_templates 写接口的事务执行处，捕获 `is_deadlock` → `AppError` 409「操作冲突，请重试」（与 import 路径口径一致）。优先在 error.rs 统一映射（若 From<sqlx::Error> 可拦截），否则各路径显式匹配。
- [ ] **Step 6: 测试通过**：`cargo test` 全绿。
- [ ] **Step 7: 提交**：`fix: 多单位链锁序确定化+主写路径死锁映射 409，单位占用检查去多余行锁（H1）`

### Task 2: H2 单位删除/改名漏查多单位链引用（Rust + Node）

**Files:**
- Modify: `backend/src/routes/units.rs`（update 占用检查 :234、remove :290 补 product_units）
- Modify: `dev/api-server.js`（units PUT :688、DELETE :722 同步）
- Test: `backend/tests/defects.rs`（追加 `unit_in_chain_delete_400`）

**Interfaces:**
- Consumes: Task 1 的 units.rs 占用检查位置。
- Produces: 错误文案「单位被商品多单位链引用，请先解除相关商品的多单位配置」（400）供 Task 4 断言。

- [ ] **Step 1: 写失败测试**：`defects.rs` 追加 `unit_in_chain_delete_400`——建三级分类与计数单位 链甲/链乙；建商品（unit=链甲，multi_unit，units=[{to_unit:链乙, qty:1}]）；DELETE 链乙 → 预期 400 且 error 含「多单位链引用」；PUT 链甲改名 → 同预期。当前实现：1452 → 500，测试 FAIL。
- [ ] **Step 2: 运行确认失败**：`cargo test unit_in_chain_delete_400`，预期 500。
- [ ] **Step 3: 实现 Rust**：units update 改名占用检查与 remove 删除占用检查，SQL 改为同时查 `products.unit = ?` 与 `EXISTS(SELECT 1 FROM product_units WHERE from_unit = ? OR to_unit = ?)`；命中 product_units → 400「单位被商品多单位链引用，请先解除相关商品的多单位配置」；命中 products.unit → 保留原文案。
- [ ] **Step 4: 测试通过**：`cargo test unit_in_chain_delete_400` PASS；`cargo test` 全绿。
- [ ] **Step 5: 同步 Node**：api-server.js units PUT(:688)/DELETE(:722) 占用检查同样补 product_units 查询与同文案。
- [ ] **Step 6: 提交**：`fix: 单位删除/改名补 product_units 占用检查，多单位链引用返回 400（H2）`

### Task 3: H3 绑定弹窗二次打开勾选不重置 + 确认静默丢失（前端）

**Files:**
- Modify: `frontend/src/routes/(app)/products/batch-templates/+page.svelte`（ProductPickerModal 加 key；saveBind 守卫命中 toast）

**Interfaces:**
- Consumes: 现有 `pickerReqSeq`（每次 openBind 递增）。
- Produces: 无。

- [ ] **Step 1: 加 key 强制重建**：`<ProductPickerModal key={pickerReqSeq} ...>`，确保每次打开（含弹窗未关时切换模版）按新 `pickerInit.selected` 初始化勾选。
- [ ] **Step 2: 守卫命中提示**：`saveBind` 中 `if (pickerInitSeq !== pickerReqSeq) { showToast('绑定目标已变更，请重新选择'); return; }`（原为静默 return）。
- [ ] **Step 3: 构建验证**：`npx vite build` 通过。
- [ ] **Step 4: 浏览器验证**：dev 服务运行时——登录 admin → 批次模版页 → 打开模版 A 的绑定商品弹窗（不关）→ 点模版 B 的绑定商品 → 确认弹窗勾选已重置为 B 的已绑商品（非 A 的残留）→ 确定保存成功；再测：弹窗开着时点另一行绑定后直接确定，若目标已变更应出现 toast 提示。
- [ ] **Step 5: 提交**：`fix: 绑定弹窗按请求序号重建组件，过期确认提示而非静默（H3）`

### Task 4: 回归与契约测试抽查

**Files:**
- Modify: `dev/tests/run-tests.mjs`（追加单位链占用 400 断言；死锁 409 文案抽查可选）

- [ ] **Step 1: 契约测试补断言**：run-tests.mjs 单位段追加——建商品多单位链后 DELETE 链中单位 → 400 且文案含「多单位链引用」。
- [ ] **Step 2: 全量回归**：`cargo test`、`MYSQL_BIN=/tmp/mysql-wrap.sh node dev/tests/run-tests.mjs`、`node frontend/tests/parse.test.mjs`、`npx vite build` 全绿。
- [ ] **Step 3: 提交**：`test: 契约测试补单位多单位链占用断言（批次 1A 回归）`

---

## 后续批次（本计划不含，批准 1A 后另行展开）

批次 1B（中严重度 M1–M9 双端）、批次 2（前端 M10–M12+低项）、批次 3（测试+文档）见设计文档，待 1A 完成后按同流程出计划。
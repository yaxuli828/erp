# 缺陷修复批次实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 按已批准设计修复排查出的高/中严重度缺陷，并将 Node 镜像后端与 Rust 契约全量对齐。

**Architecture:** 三段实施：① Rust 后端修复（越权+中严重度）；② 前端修复（导入口径+交互缺陷）；③ Node api-server.js 全量同步 + 契约测试补强。每段独立提交、独立验证。

**Tech Stack:** Rust/Axum/SQLx（backend/）、SvelteKit/Svelte 5（frontend/）、Node http+mysql2（dev/api-server.js）

**Spec:** docs/superpowers/specs/2026-12-10-defect-fix-batch-design.md

## Global Constraints

- 修 Rust 必须同步 dev/api-server.js（契约一致约定），本计划 Task 4 统一同步。
- 不新增权限点、不改表结构、不改接口对外形状。
- 中文注释、中文提交信息；每 Task 完成即提交。
- 环境：node 需 `export PATH="$HOME/.local/node-v26.14.0-darwin-arm64/bin:$PATH"`；cargo 需 `export PATH="$HOME/.local/rust/bin:$HOME/.local/cargo-home/bin:$PATH"`。
- 集成测试需本地 MySQL（docker compose，127.0.0.1:3306 root/root，库 erp）。

## Review Focus

- 仅授 `data:batch_template:own` 的用户访问他人模版 → 必须 404（Task 1 测试钉住）。
- 搜索词含 `%`/`_` → 按字面匹配而非通配符（Task 2 测试钉住）。
- 密码含尾随空格 → 校验口径与实际哈希一致，不因 trim 产生"看似相同却登录失败"（Task 2 测试钉住）。
- 导入文件含已存在单位/超长名称 → 预览即报错阻断，不再出现"预览可成功、提交却失败"（Task 3 测试/浏览器验证钉住）。
- Node 建单位不填别名 → 落库别名=名称，与 Rust 一致（Task 4/5 测试钉住）。

---

### Task 1: H1 批次模版数据范围越权（Rust）

**Files:**
- Modify: `backend/src/routes/batch_templates.rs`（get_one ~:334、bound_products ~:486、update ~:397、remove ~:450、set_products ~:558）
- Test: `backend/tests/rbac.rs`（追加用例）

**Interfaces:**
- Consumes: `units.rs` 中数据范围解析模式（`data:batch_template:all/own/none` 的判定方式，参考 list 接口 :222-239 已实现的 scope 逻辑，抽成可复用的小函数如 `scope_of(session) -> Scope`）。
- Produces: 写接口共用的校验函数 `ensure_visible(pool, auth, template_id) -> Result<(), AppError>`（404 语义）。

- [ ] **Step 1: 写失败测试**：在 `backend/tests/rbac.rs` 追加 `batch_template_own_scope`——创建用户 A/B，A 授 `menu:batch_template` + `btn:batch_template:update/delete` + `data:batch_template:own`；A 建模版 T1；A PUT/DELETE T1 成功；B（own 范围）对 T1 的 GET/PUT/DELETE 均 404。
- [ ] **Step 2: 运行确认失败**：`cargo test batch_template_own_scope`（预期 FAIL，当前越权可通）。
- [ ] **Step 3: 实现**：抽 scope 解析；`ensure_visible`：查模版（带 created_by），scope=none 或（own 且 created_by≠当前用户）→ 返回 404「模版不存在」；get_one/update/remove/bound_products/set_products 入口调用。set_products 还需对每个绑定商品校验目标模版可见（同一模版 id，天然覆盖）。
- [ ] **Step 4: 测试通过**：`cargo test`（全量，确认无回归）。
- [ ] **Step 5: 提交**：`fix: 批次模版写接口补 data:batch_template:own 数据范围校验，越权访问返回 404`

### Task 2: 中严重度 Rust 修复

**Files:**
- Modify: `backend/src/routes/products.rs`（remove :743-750 事务化；取号 :434-442 移入事务；LIKE 转义 :366）
- Modify: `backend/src/routes/batch_templates.rs`（LIKE 转义 :245,:506-509）
- Modify: `backend/src/routes/users.rs`（密码口径 :18-23；admin 比较 :435,:571,:608 改 eq_ignore_ascii_case）
- Modify: `backend/src/routes/units.rs`（unit_type trim :132；LIKE 转义若有搜索）
- Modify: `backend/src/routes/categories.rs`、`backend/src/routes/rbac.rs`（rbac delete_role 事务化 :258-285；set_role_perms 1452→400 :342-361）
- Modify: `backend/src/main.rs`（ERP_ENV 大小写不敏感含 prod；production 下 CORS_ORIGIN 未配置拒启 :54-57）
- Test: `backend/tests/rbac.rs` 或新建 `backend/tests/defects.rs`

**Interfaces:**
- Produces: `fn escape_like(s: &str) -> String`（转义 `\` `%` `_`，放 `backend/src/routes/mod.rs` 公共处，SQL 用 `LIKE ? ESCAPE '\\'`）——Task 4 Node 同步需要同样语义。

- [ ] **Step 1: 写失败测试**：`like_wildcard_literal`（商品名含 `100%` 测试数据，搜 `100%` 只命中它，搜 `100` 不因此误伤）；`password_trailing_space`（密码 `"secret "` 创建成功后用 `"secret "` 登录成功、`"secret"` 登录 401——钉住校验与哈希同口径）；`system_unit_delete_403`（顺带钉住 Task 5 要修的断言口径）。
- [ ] **Step 2: 运行确认失败**。
- [ ] **Step 3: 实现**：
  - `escape_like`：`s.replace('\\',"\\\\").replace('%',"\\%").replace('_',"\\_")`，所有 `format!("%{t}%")` 改 `format!("%{}%", escape_like(&t))` 并加 `ESCAPE '\\'`；
  - products.remove：`begin()` 后先删条码再删商品，`commit()`；
  - 取号移入事务：`begin()` → 取号 → 校验 → 写入 → `commit()`（事务回滚则序号已耗，注释说明接受跳号）；
  - 密码：`check_password_len` 改为对原始串 `chars().count()` 判 6–72（不再 trim），注册/创建/改密/导入四处统一；
  - unit_type：`p.unit_type.trim() != "count"`；
  - admin 比较：三处 `c == "admin"` 改 `c.eq_ignore_ascii_case("admin")`；
  - rbac：delete_role 包事务（used 检查+删除原子）；set_role_perms 捕获 1452 → 400「角色不存在或已被删除」；
  - main.rs：`ERP_ENV.eq_ignore_ascii_case("production") || eq_ignore_ascii_case("prod")`；production 且 CORS_ORIGIN 为空 → panic 拒启（消息说明配置方法）。
- [ ] **Step 4: `cargo test` 全绿 + `cargo clippy` 零告警**。
- [ ] **Step 5: 提交**：`fix: 后端中严重度缺陷批量修复（删除事务化/取号入事务/LIKE 转义/密码口径/admin 比较/rbac 并发/部署缺省）`

### Task 3: 前端导入口径与交互缺陷

**Files:**
- Modify: `frontend/src/lib/unitsImport.js`（已存在→error；补名称≤64/别名≤255 码点校验）
- Modify: `frontend/src/routes/(app)/products/categories/+page.svelte`（validateCategories 同口径）
- Modify: `frontend/src/routes/(app)/users/+page.svelte`（validateUsers 检查已存在是否警告口径，如是改 error；长度校验对齐后端）
- Modify: `frontend/src/lib/ImportModal.svelte`（handleFile 加 reqSeq）
- Modify: `frontend/src/routes/(app)/roles/+page.svelte`（load 拆分；savePerms 加 saving 守卫）
- Modify: `frontend/src/routes/(app)/products/batch-templates/+page.svelte`（saveBind 纳入 pickerReqSeq 守卫）
- Modify: `frontend/src/routes/(app)/products/maintenance/+page.svelte`（toast 外层条件排除 showEdit）

**Interfaces:**
- Consumes: Task 2 的口径定义（长度=Unicode 码点、已存在=失败）。

- [ ] **Step 1: unitsImport/categories/users 校验改造**：已存在项移入 errors（文案「单位 X 已存在，请从文件删除后重新导入」/分类/用户同句式）；新增长度校验（`[...name].length > 64`、别名 `> 255` → error）。
- [ ] **Step 2: ImportModal reqSeq**：`let fileSeq = 0;` handleFile 开头 `const seq = ++fileSeq`，解析完成后 `if (seq !== fileSeq) return`。
- [ ] **Step 3: 前端小修四项**（roles load 拆分参照 users 页注释模式；savePerms `if (saving) return`；saveBind 回调里比对 pickerReqSeq；maintenance toast 条件 `{#if toast && !showAdd && !showEdit}`）。
- [ ] **Step 4: 构建 + 浏览器验证**：`npx vite build` 通过；浏览器走一遍单位导入（含已存在行→预览显示错误阻断；拖两个文件快速切换→预览不错位）；roles 页正常加载；编辑弹窗保存失败只弹一个 toast。
- [ ] **Step 5: 提交**：`fix: 导入口径与后端对齐（已存在阻断+长度校验）；ImportModal 防错位；roles/batch-templates/maintenance 交互修复`

### Task 4: Node api-server.js 全量同步

**Files:**
- Modify: `dev/api-server.js`（全部同步项）

**Interfaces:**
- Consumes: Task 2 的 escape_like 语义、密码口径、rbac 文案；Task 1 的 batch_templates 404 语义；Rust 源码为唯一基准。

- [ ] **Step 1: 数据与文案同步**（对照 Rust 逐处）：
  - 别名留空=名称（create :509-510 / update :621 / import :544 三处回填 name）；
  - 错误文案 10 处：单位重名「单位 X 已存在」、用户重名、分类重名「同级下已存在同名分类」、角色「编码和名称不能为空」、权限态「未知权限编码 X」/「非法权限状态 Y」、商品 POST 单位不匹配「单位「u」与商品类型不匹配」、500「数据库操作失败」；
  - batch_templates 写接口补 own/none 范围 → 404「模版不存在」。
- [ ] **Step 2: 行为口径同步**：units PUT/DELETE 与 batch-templates /:id/products 先 requirePerm 后查库；非字符串 password/username→422；convert qty 非数字→422；parsePaging 严格整数（`/^\d+$/`）；register 回包失败降级返回 token；/convert、/me、/bootstrap 方法校验 405；未知路由空体 404；LIKE 转义同 escape_like。
- [ ] **Step 3: Node 自身缺陷**：bcrypt 全改 `bcrypt.hash/compare` async（hashSync/compareSync 4 处替换，调用方加 await）；readBody 限 2MB（import 路由 10MB，超限 413）；JWT sub 比较常量时间（crypto.timingSafeEqual）；无 exp token 拒绝；withAdminLock 释放失败 `console.warn`。
- [ ] **Step 4: 语法自检**：`node --check dev/api-server.js`；启动冒烟：`node dev/api-server.js` + `curl /api/health`。
- [ ] **Step 5: 提交**：`fix: Node 镜像后端与 Rust 契约全量同步（别名默认/文案/口径/422/分页/方法约束/bcrypt 异步/body 限体积）`

### Task 5: 契约测试补强

**Files:**
- Modify: `dev/tests/run-tests.mjs`

**Interfaces:**
- Consumes: Task 4 对齐后的 Node 行为。

- [ ] **Step 1: 修过期断言**：系统单位 PUT 断言 400→403（与实现一致）。
- [ ] **Step 2: 补用例**：分页（page/page_size 响应形状与全量兼容）；convert（计重换算 + 计数 422）；multi_unit（合法链 200 / 计重→计重 400）；RBAC（无权限 403、own 范围只见本人）；token 吊销（改密后旧 token 401）；导入 failed 文案断言（单位重名文案=「单位 X 已存在」）；别名默认（不填别名创建→响应 alias=名称）；LIKE 字面（含 % 名称搜索）。
- [ ] **Step 3: 去硬编码**：socket/端口/账号/库名从 `process.env` 读（默认值保持现状兼容）；启动失败路径清理 erp_test 与子进程。
- [ ] **Step 4: 运行**：`node dev/tests/run-tests.mjs` 全绿（含既有前端 parse 测试串联）。
- [ ] **Step 5: 提交**：`test: 契约测试补强（分页/convert/多单位/RBAC/吊销/文案断言）并修过期断言与硬编码`

### Task 6: 收尾验证与文档

**Files:**
- Modify: `openspec/specs/batch-template/spec.md`（补数据范围 Requirement）
- Modify: `openspec/specs/user-management/spec.md`（密码口径修正）
- Modify: `docs/wiki/09-Modules-Overview.md`（风险清单勾销：双端漂移、测试缺口）
- Modify: `docs/wiki/08-UI-Iteration.md`（如导入口径变化需要记录）

- [ ] **Step 1: 全量回归**：`cargo test`、`node dev/tests/run-tests.mjs`、`node frontend/tests/parse.test.mjs`、`npx vite build` 全绿。
- [ ] **Step 2: 浏览器抽验**：登录 → 批次模版越权路径（用测试账号）→ 单位导入 → 商品搜索 `%`。
- [ ] **Step 3: 文档更新 + 提交推送**：`docs: 规格与 wiki 同步本批次修复（越权语义/密码口径/风险勾销）`；`git push`（网络可用时）。
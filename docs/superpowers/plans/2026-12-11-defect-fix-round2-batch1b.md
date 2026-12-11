# 缺陷修复第二轮 · 批次 1B 实施计划（中严重度 M1–M9，双端）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans（用户已确认 Native 内联执行）to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 修复第二轮全量排查发现的 9 项中严重度缺陷（M1–M9），Rust 与 Node 镜像后端契约保持一致。

**Architecture:** 每项按「定位双端现状 → 失败测试（可测者）→ 修复 → 契约测试钉住 → 双端回归」推进。改动集中于 `backend/src/routes/*`、`backend/src/error.rs`、`dev/api-server.js`、`dev/tests/run-tests.mjs`；不动前端、不改表结构、不新增权限点、不改接口对外形状。

**Tech Stack:** Rust（axum 0.8 + sqlx 0.8 + MySQL）、Node 镜像后端（dev/api-server.js，原生 http + mysql2）、契约测试（dev/tests/run-tests.mjs：独立 erp_test 库 + 独立 api-server 实例，check()/api() 断言风格）。

**Spec:** `docs/superpowers/specs/2026-12-10-defect-fix-round2-design.md`「批次 1B：中严重度」表格节（本批权威修法依据）。

## Global Constraints

- 双端契约一致是既有约定：修 Rust 必须同步 dev/api-server.js（反之亦然）。
- 中文注释、中文提交；每任务验证通过后提交。
- 环境：node `export PATH="$HOME/.local/node-v26.14.0-darwin-arm64/bin:$PATH"`；cargo `export PATH="$HOME/.local/rust/bin:$HOME/.local/cargo-home/bin:$PATH"`；契约测试 `MYSQL_BIN=/tmp/mysql-wrap.sh node dev/tests/run-tests.mjs`（仓库根执行；/tmp/mysql-wrap.sh 为 docker exec mysql 包装，缺失时重建：`#!/bin/sh` + `exec docker exec -i erp-mysql mysql --default-character-set=utf8mb4 -uroot -proot "$@"`）。
- 验证命令：Rust `cd backend && cargo test`；契约 `MYSQL_BIN=/tmp/mysql-wrap.sh node dev/tests/run-tests.mjs`（批次 1A 基线 82/82 全绿，只增不减）。
- 直接在 main 分支作业（批次 1A 同惯例，用户已批准该流程）。
- 契约测试仅打 Node 服务（run-tests.mjs 自行 spawn api-server.js）；Rust 侧行为以 cargo test（编译+单元）+ 代码审查 + Node 镜像行为推断验证，这是本仓库既定实践。

## Review Focus

最可能出问题的输入类，各由所属任务的测试钉住：

1. JSON 数值溢出（`1e400`）：Node `JSON.parse` 产出 Infinity 而 Rust serde_json 直接 422——Node 侧多单位链必须显式 400 拒绝（Task 6 测试）。
2. 非字符串字段（`{"name":123}`）：Rust serde 422，Node 不得 String() 强转静默放行（Task 10 测试）。
3. 损坏 JSON body：Rust axum Json 语法错误 422，Node 原先静默当 `{}`（Task 10 测试）。
4. `page_size=+5`：Rust i64::parse 接受前导 +，Node 原先拒绝（Task 10 测试）。
5. 并发删除商品：remove 须以行锁/rows_affected 判定返回 404 而非假 204（Task 7；契约套件无并发用例，以代码审查+回归钉住）。

本批不引入、仅记录到 wiki 风险清单的残余分叉（均未在设计中点名，不属本批范围）：缺字段 Node 400 vs Rust 422（serde missing field）；必填字段 null；未认证+损坏 JSON 的 401/422 顺序（Node readBody 先于路由）；`convert?qty=abc` Node 422 vs Rust Query 拒绝 400；users import 行内 display_name/role 非字符串强转。

终审补充（批次 1B 收尾审查追加，批次 3 wiki 一并承接）：
- 损坏 JSON：Node 422 JSON vs Rust axum Json 语法错误 400 纯文本（axum 422 仅限 Json 类型不符；统一需 Rust rejection 层，属对外形状变更）；
- products spec/brand/unit 非字符串 Node String() 强转放行 vs Rust 422（M9b 同类，未入本批适用面）；
- users role_ids 非数组 Node 静默忽略 vs Rust serde 422；
- page_size 大数溢出：Node Number() 钳制 500 返回 200 vs Rust i64::parse 溢出 400。

---

### Task 1: M1 register 降级回包同形（Rust + Node）

**Files:**
- Modify: `backend/src/routes/auth.rs`（register 回包角色查询 Err 分支，约 263-272 行）
- Modify: `dev/api-server.js`（register 降级 catch，约 462-467 行）

**Interfaces:**
- Produces: 双端 register 降级回包 user 对象形状 `{id, username, display_name, role:'admin', roles:['admin'], permissions:[], is_admin:true}`（Node 全量降级；Rust 为角色查询失败时 role_codes 兜底 `["admin"]`，经既有 is_admin 兜底逻辑（auth.rs:276）与 legacy role 兜底（auth.rs:298）自然得到同形）。

**Ruling（已决，记账）:** 设计括注的兜底形状（roles:['admin']/is_admin:true）与 Rust 当前实际降级输出（roles:[]/is_admin:false）不一致。按「双端一致 + 括注显式值」裁定：两端统一为括注形状——注册首个用户必为管理员是端点不变量，降级时按已知真实兜底；Rust 改动 2 行，成本可忽略。若误：降级瞬间回包多报一个角色绑定，/me 可自愈。

- [ ] **Step 1: Node 降级兜底对象**

`dev/api-server.js` register（约 462-467 行）`catch { user = null; }` 改为构造兜底对象：

```js
} catch {
    // 降级兜底（与 Rust register 同形）：注册已成功落库且首个用户必为 admin——
    // 回读失败时构造已知真实的兜底对象而非 null（token 仍可交付，/me 可补齐）
    user = { id: r.insertId, username, display_name: displayName, role: 'admin', roles: ['admin'], permissions: [], is_admin: true };
}
```

- [ ] **Step 2: Rust 角色查询失败兜底**

`backend/src/routes/auth.rs` register 角色查询 Err 分支（约 263-272 行）：

```rust
Err(e) => {
    // 降级按 admin 兜底：注册首个用户必为管理员（admin 角色绑定在同一已提交事务内），
    // 角色查询失败时回包 roles 置 ["admin"]，经下方 is_admin 兜底逻辑得 is_admin=true，
    // 与 Node register 降级回包同形（设计批次 1B M1）
    tracing::warn!("register 回包角色查询失败，降级按 admin 兜底: {e:?}");
    role_codes = vec!["admin".to_string()];
}
```

- [ ] **Step 3: 验证**

降级路径无法在契约套件注入故障（无故障注入机制），以回归钉住：`cd backend && cargo test` 绿；契约测试「注册管理员成功」等既有用例绿（正常路径形状不变）。

- [ ] **Step 4: 提交**

```bash
git add backend/src/routes/auth.rs dev/api-server.js
git commit -m "fix: register 降级回包与 Rust 同形兜底对象，角色查询失败按 admin 兜底（M1）"
```

---

### Task 2: M2 users 导入密码口径（Rust）

**Files:**
- Modify: `backend/src/routes/users.rs:187`（import 行内密码校验）

**Interfaces:**
- Consumes: 同文件 `check_password_len`（users.rs:20，原始串码点 6–72）。
- Produces: 无（行为修正）。Node 侧已正确（api-server.js:1790-1795 码点口径），仅核对不改。

**背景:** 现校验 `item.password.trim().len() < 6 || item.password.len() > PASSWORD_MAX` 按字节且下限误用 trim 值，而哈希用原始串（users.rs:219）——「校验 trim 而哈希原始串」歧义。25 个 CJK 字符（75 字节/25 码点）当前被误拒。

- [ ] **Step 1: 改调 check_password_len**

users.rs:187 替换为（失败仍按行记录，不整单报错）：

```rust
if check_password_len(&item.password).is_err() {
    result.failed.push(UserFailedRow { row: i + 1, cols, reason: "密码长度须在 6–72 位之间".into() });
    continue;
}
```

- [ ] **Step 2: 契约测试钉住 Node 既有正确口径（防回归；修复前即绿，非 RED）**

`dev/tests/run-tests.mjs` users 段追加：

```js
r = await api('POST', '/api/users/import', { items: [{ username: '密码码点', password: '密'.repeat(25) }] });
check('导入 CJK 25 字密码成功（码点口径）', r.status === 200 && r.data.created === 1, r.data);
```

- [ ] **Step 3: 验证**

`cd backend && cargo test` 绿；契约测试全绿（含新用例）。

- [ ] **Step 4: 提交**

```bash
git add backend/src/routes/users.rs dev/tests/run-tests.mjs
git commit -m "fix: users 导入密码校验改 check_password_len 原始串码点口径（M2）"
```

---

### Task 3: M3 商品字段长度校验（Rust + Node）

**Files:**
- Modify: `backend/src/routes/products.rs`（create 约 425-445、update 约 613-633、normalize_barcodes push 约 278-287）
- Modify: `dev/api-server.js`（products create 约 1103-1137、update 约 1217-1268、normalizeBarcodes push 约 984-990）

**Interfaces:**
- Produces: 校验文案（双端一致）：`商品名称最长 128 位` / `规格最长 128 位` / `品牌最长 128 位` / `条码最长 64 位`（均 400，码点口径，对应 products.name/spec/brand VARCHAR(128)、product_barcodes.barcode VARCHAR(64)）。

- [ ] **Step 1: 写失败测试**

`dev/tests/run-tests.mjs` products 段追加（复用既有三级分类/单位夹具，按实际夹具名调整）：

```js
r = await api('POST', '/api/products', { name: '长'.repeat(129), category_id: <三级分类id>, product_type: 'count', unit: '<计数单位>' });
check('商品名称超长 400', r.status === 400 && r.data.error === '商品名称最长 128 位', r.data);
r = await api('POST', '/api/products', { name: '条码商品甲', category_id: <三级分类id>, product_type: 'count', unit: '<计数单位>', barcode: '1'.repeat(65) });
check('条码超长 400', r.status === 400 && r.data.error === '条码最长 64 位', r.data);
r = await api('POST', '/api/products', { name: '规格商品甲', category_id: <三级分类id>, product_type: 'count', unit: '<计数单位>', spec: '规'.repeat(129) });
check('规格超长 400', r.status === 400 && r.data.error === '规格最长 128 位', r.data);
```

- [ ] **Step 2: 运行确认 FAIL**

Run: `MYSQL_BIN=/tmp/mysql-wrap.sh node dev/tests/run-tests.mjs`
Expected: 新用例 FAIL（当前超长静默放行 → 200 或 1406→500）。

- [ ] **Step 3: Rust 实现**

- create/update 的 name 非空检查后追加 `if name.chars().count() > 128 { return Err(AppError::BadRequest("商品名称最长 128 位".into())); }`；
- spec/brand trim 后同样追加 128 检查（文案「规格最长 128 位」「品牌最长 128 位」）；
- `normalize_barcodes` 的 push 闭包内、去重前追加：trim 非空后 `if b.chars().count() > 64 { return Err(AppError::BadRequest("条码最长 64 位".into())); }`（create/update 共用）。

- [ ] **Step 4: Node 实现**

- create/update 对应位置追加 `[...name].length > 128` / `[...spec].length > 128` / `[...brand].length > 128` 检查（文案同上）；spec/brand 目前内联在 INSERT 参数里（create 约 1164、update 约 1268），先提取为变量再校验；
- `normalizeBarcodes` push：`if (!b) return;` 后追加 `if ([...b].length > 64) throw new ApiError(400, '条码最长 64 位');`。

- [ ] **Step 5: 验证**

契约测试新用例 PASS、全量绿；`cd backend && cargo test` 绿。

- [ ] **Step 6: 提交**

```bash
git add backend/src/routes/products.rs dev/api-server.js dev/tests/run-tests.mjs
git commit -m "fix: 商品 name/spec/brand≤128、barcode≤64 码点长度校验，超长 400（M3）"
```

---

### Task 4: M4 商品编码取号移出写事务（Rust）

**Files:**
- Modify: `backend/src/routes/products.rs`（create 约 447-462 取号段）

**Interfaces:**
- Produces: `code: String`（SP+10 位序号），供 create 后续 INSERT 使用；Node 已是独立连接模式（api-server.js:1126-1136），本任务仅改 Rust 对齐，Node 不动。

**背景:** 现取号在写事务内（products.rs:453-461），product_code_seq 行锁持有至整个写事务结束，拉长并发创建串行窗口。跳号已被接受（LAST_INSERT_ID 不可回退）。

- [ ] **Step 1: 移出事务**

create 中把取号两段（UPDATE + SELECT LAST_INSERT_ID，必须同一连接）移到 `state.db.begin()` 之前，用池连接独立执行（自动提交，语句结束即释放行锁）：

```rust
// 商品编码：SP + 10 位序号，经 product_code_seq 行锁原子取号（避免并发下 MAX+1 重复）。
// 取号在写事务外独立执行（自动提交，行锁随语句即时释放）：避免写事务全程持有 seq 行锁、
// 拉长并发创建串行窗口（与 Node 镜像 api-server.js 取号模式一致）；
// 事务失败回滚时序号已耗（LAST_INSERT_ID 不可回退），接受跳号——编码只要求唯一递增
let code = {
    let mut seq_conn = state.db.acquire().await?;
    sqlx::query("UPDATE product_code_seq SET n = LAST_INSERT_ID(n + 1) WHERE id = 1")
        .execute(&mut *seq_conn)
        .await?;
    let (n,): (i64,) = sqlx::query_as("SELECT CAST(LAST_INSERT_ID() AS SIGNED)")
        .fetch_one(&mut *seq_conn)
        .await?;
    format!("SP{n:010}")
};
let mut tx = state.db.begin().await?;
```

事务内原取号两行删除；INSERT 改用 `&code`。注释同步更新（原「取号在事务内执行」段）。

- [ ] **Step 2: 验证（回归）**

契约测试全绿（既有多处建商品用例钉住 code 生成与唯一性）；`cd backend && cargo test` 绿。并发行为无自动化用例（既定实践：代码审查+注释钉住）。

- [ ] **Step 3: 提交**

```bash
git add backend/src/routes/products.rs
git commit -m "fix: 商品编码取号移出写事务，缩短 product_code_seq 行锁持有（M4）"
```

---

### Task 5: M5 创建用户条件取 AdminLock（Rust + Node）

**Files:**
- Modify: `backend/src/routes/users.rs`（create 约 431 取锁、475 释放）
- Modify: `dev/api-server.js`（users create 约 1754-1756）

**Interfaces:**
- Produces: 双端 create 仅当角色集含 admin（ci 口径）时持全局管理员锁；非 admin 创建不取锁（创建不减少管理员数，无需与删除/改角色串行化；与 import/update 既有条件取锁口径统一）。

- [ ] **Step 1: Rust 条件取锁**

users.rs create：role_codes 已在取锁前解析完成（约 403-420），把约 431 行无条件取锁改为：

```rust
// 与 import/update 口径统一：仅角色集含 admin（ci 判定，与 import has_admin_row 一致）才取
// 全局管理员锁——创建非 admin 用户不改变管理员数量，无需与删除/改角色串行化
let mut admin_lock = if role_codes.iter().any(|c| c.eq_ignore_ascii_case("admin")) {
    Some(crate::routes::AdminLock::acquire(&state.db).await?)
} else {
    None
};
```

释放处（约 475）改 `if let Some(lock) = admin_lock.as_mut() { lock.release().await; }`（同 import 模式）。

- [ ] **Step 2: Node 条件取锁**

api-server.js users create（约 1754-1756）：取锁前预查角色编码决定是否需要锁：

```js
// 与 Rust/import 口径统一：仅角色集含 admin（ci）才持全局管理员锁——
// 创建非 admin 用户不改变管理员数量，无需与删除/改角色串行化
const [roleRows] = await pool.query('SELECT code FROM roles WHERE id IN (?)', [body.role_ids ?? []]);
const needAdminLock = roleRows.some((r) => String(r.code).toLowerCase() === 'admin');
const id = needAdminLock
    ? await withAdminLock((conn) => createUser({ ...body, username, display_name: display }, conn, auth.username))
    : await createUser({ ...body, username, display_name: display }, auth.username);
```

（mysql2 自动展开 `IN (?)` 数组；空数组 → 无行 → 不取锁；createUser ownTx=true 自管事务，db=pool 时自取连接。）

- [ ] **Step 3: 验证（回归）**

契约测试全绿（既有建用户/防零管理员/导入 admin 用例覆盖锁路径）；`cd backend && cargo test` 绿。

- [ ] **Step 4: 提交**

```bash
git add backend/src/routes/users.rs dev/api-server.js
git commit -m "fix: 创建用户仅角色集含 admin 时取 AdminLock，与 import 口径统一（M5）"
```

---

### Task 6: M6 f64 无穷值 is_finite 检查（Rust + Node）

**Files:**
- Modify: `backend/src/error.rs`（新增 422 变体）
- Modify: `backend/src/routes/units.rs`（convert 约 463）
- Modify: `backend/src/routes/products.rs`（validate_unit_chain 毛重/皮重/数量倍数检查段，约 190-227）
- Modify: `dev/api-server.js`（validateUnitChain 约 1038-1050）

**Interfaces:**
- Produces: `AppError::UnprocessableEntity(String)` → 422（error.rs，对齐 serde 反序列化失败的 axum 口径）；双端校验文案：`毛重须为有限数值` / `皮重须为有限数值` / `第 N 级转换的数量倍数须为有限数值`（400）；convert 非有限 qty → 422 `qty 必须为数字`（Node 既有，Rust 对齐）。

**背景:** `Infinity > 0.0` 为 true——无穷值穿透现有比较直接入库。Node `JSON.parse('1e400')` 产出 Infinity（Rust serde_json 对越界字面量直接 422，故 Rust 侧为防御性钉住；Node 侧为真实漏洞）。Rust convert `?qty=inf` 可被 f64 解析接受 → 结果 inf → 序列化失败 500（Node 已 422）。

**关键顺序:** is_finite 检查放在既有比较之后——NaN/缺失值仍由既有比较拒绝（保持原文案），仅 +Infinity 落到新检查，避免改变既有错误文案。

- [ ] **Step 1: 写失败测试**

`dev/tests/run-tests.mjs` 追加（复用既有多单位夹具：计重单位+计数单位；按实际夹具调整）：

```js
r = await api('POST', '/api/products', { name: '无穷毛重商品', category_id: <三级分类id>, product_type: 'weight', unit: '<计重单位>', multi_unit: true, units: [{ to_unit: '<计数单位>', gross_weight: 1e400 }] });
check('毛重无穷值 400', r.status === 400 && r.data.error === '毛重须为有限数值', r.data);
r = await api('POST', '/api/products', { name: '无穷倍数商品', category_id: <三级分类id>, product_type: 'count', unit: '<计数单位>', multi_unit: true, units: [{ to_unit: '<计数单位2>', gross_weight: undefined, qty: 1e400 }] });
check('数量倍数无穷值 400', r.status === 400 && r.data.error === '第 1 级转换的数量倍数须为有限数值', r.data);
r = await api('GET', '/api/units/convert?from=<计重单位>&to=<计重单位2>&qty=inf');
check('convert qty 无穷 422', r.status === 422 && r.data.error === 'qty 必须为数字', r);
```

- [ ] **Step 2: 运行确认 FAIL**

Expected: 前两条 FAIL（当前 Infinity 穿透 → 入库或 500）；第三条 Node 已绿（钉住既有行为）。

- [ ] **Step 3: error.rs 加 422 变体**

```rust
/// 请求参数类型/格式错误（对齐 serde 反序列化失败的 axum 口径：Json/Query 拒绝亦为 422）
UnprocessableEntity(String),
```

IntoResponse match 增臂：`AppError::UnprocessableEntity(msg) => (StatusCode::UNPROCESSABLE_ENTITY, msg),`

- [ ] **Step 4: Rust 实现**

- units.rs convert（约 463 `let qty = q.qty.unwrap_or(1.0);` 后）：

```rust
// is_finite 防御：?qty=inf/NaN 可被 f64 解析接受，无穷值令结果序列化失败变 500；
// 与 Node 端 Number.isFinite 口径一致（422）
if !qty.is_finite() {
    return Err(AppError::UnprocessableEntity("qty 必须为数字".into()));
}
```

- products.rs validate_unit_chain：毛重 `if !(gross > 0.0)` 检查后追加 `if !gross.is_finite() { return Err(BadRequest("毛重须为有限数值")) }`；皮重 `if !(tare >= 0.0)` 后追加「皮重须为有限数值」；数量倍数 `if !(qty > 0.0)` 后追加 `format!("第 {} 级转换的数量倍数须为有限数值", i + 1)`。各加一行注释：serde_json 对越界 JSON 字面量已 422，此处为防御性钉住 + 与 Node（JSON.parse 产出 Infinity）同口径。

- [ ] **Step 5: Node 实现**

api-server.js validateUnitChain：`if (!(gross > 0))` 后追加 `if (!Number.isFinite(gross)) throw new ApiError(400, '毛重须为有限数值');`；`if (!(tare >= 0))` 后追加「皮重须为有限数值」；`if (!(qty > 0))` 后追加 `` `第 ${i + 1} 级转换的数量倍数须为有限数值` ``。注释与 Rust 同口径。

- [ ] **Step 6: 验证**

契约测试新用例 PASS、全量绿；`cd backend && cargo test` 绿。

- [ ] **Step 7: 提交**

```bash
git add backend/src/error.rs backend/src/routes/units.rs backend/src/routes/products.rs dev/api-server.js dev/tests/run-tests.mjs
git commit -m "fix: 多单位链 qty/毛重/皮重与 convert qty 加 is_finite 检查，防无穷值入库（M6）"
```

---

### Task 7: M7 商品删除行锁 + rows_affected（Rust + Node）

**Files:**
- Modify: `backend/src/routes/products.rs`（remove 约 743-768）
- Modify: `dev/api-server.js`（products DELETE 约 1300-1318）

**Interfaces:**
- Produces: 双端 remove 事务内先 `SELECT id FROM products WHERE id = ? FOR UPDATE`（无 → 404），删条码后 `DELETE FROM products` 判定影响行数（0 → 404）；CASCADE 解绑注释钉住语义。

**背景:** 现 remove 仅事务外预查 + 直接 DELETE，无自身行锁与影响行数判定：并发下「删条码成功、商品已被他人删除」仍返回 204 假成功；且「先条码后商品」的删除顺序与 update 的「商品→条码」锁序相反，存在死锁环风险。product_units.product_id 外键 ON DELETE CASCADE（迁移 20261209000033）：商品删除时转换链行静默解绑——预期语义，加注释不改行为。

- [ ] **Step 1: Rust 实现**

remove 事务内（`state.db.begin()` 后、删条码前）插入自身行锁：

```rust
let mut tx = state.db.begin().await?;
// 先锁商品自身行再删条码：与 update「商品→条码」锁序一致，避免与并发更新形成
// 锁序反转死锁环；兼作并发删除兜底（下方 rows_affected 判定）
let self_row: Option<(i64,)> = sqlx::query_as("SELECT id FROM products WHERE id = ? FOR UPDATE")
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
if self_row.is_none() {
    return Err(AppError::NotFound("商品不存在".into()));
}
// product_units.product_id 外键为 ON DELETE CASCADE：商品删除时转换链行随之静默解绑——
// 预期语义（链随商品消亡，无残留）；条码无外键，须同事务显式删除避免孤儿条码占唯一键
```

随后 `DELETE FROM products` 的返回改判 `rows_affected() == 0 → Err(NotFound("商品不存在"))`（原代码不判定）。事务外预查（约 749-755）保留（早退避免开事务）。事务内提前返回由 sqlx Transaction drop 自动回滚（既有模式）。

- [ ] **Step 2: Node 实现**

api-server.js products DELETE 事务内：

```js
await conn.beginTransaction();
// 先锁商品自身行再删条码：与 update「商品→条码」锁序一致，避免死锁环；兼作并发删除兜底
const [selfRow] = await conn.query('SELECT id FROM products WHERE id = ? FOR UPDATE', [id]);
if (!selfRow.length) throw new ApiError(404, '商品不存在');
// product_units.product_id 外键 ON DELETE CASCADE：商品删除时转换链行随之静默解绑——预期语义；
// 条码无外键，须同事务显式删除避免孤儿条码占唯一键
await conn.query('DELETE FROM product_barcodes WHERE product_id = ?', [id]);
const [del] = await conn.query('DELETE FROM products WHERE id = ?', [id]);
if (!del.affectedRows) throw new ApiError(404, '商品不存在');
await conn.commit();
```

事务外预查（约 1302-1303）保留。

- [ ] **Step 3: 验证（回归 + 审查）**

契约测试全绿（既有删商品/删后 404 用例）；`cd backend && cargo test` 绿。并发竞态无自动化用例：代码审查钉住「锁序商品→条码、rows_affected 判定、CASCADE 注释」三要点。

- [ ] **Step 4: 提交**

```bash
git add backend/src/routes/products.rs dev/api-server.js
git commit -m "fix: 商品删除事务内锁自身行+rows_affected 判定 404，CASCADE 解绑注释（M7）"
```

---

### Task 8: M8 Node admin 判定大小写不敏感（Node）

**Files:**
- Modify: `dev/api-server.js`（5 处：loadUserInfo 约 193、getAuth 约 222、users update 约 1891/1908、roles permissions PUT 约 2045）

**Interfaces:**
- Produces: 双端 admin 判定统一 ci 口径（Rust eq_ignore_ascii_case）。

**背景:** 设计列 4 处，实查 5 处（2045 roles 权限配置守卫同类，扫描漏列；裁定纳入，成本一行）。roles.code 受 ci 唯一键约束实际难以出现 'Admin' 变体（与种子 admin 冲突），故本项为防御性修复——无可行契约测试（无法造出 'Admin' 角色），以回归 + 代码审查钉住。

**Ruling（已决，记账）:** 设计言 4 处、实查 5 处同类比较（含 2045）。全部纳入：同一缺陷类，漏一处即留同类分叉；若误，仅多两行防御性比较。

- [ ] **Step 1: 5 处改 toLowerCase 比较**

- 约 193（loadUserInfo）：`const is_admin = roles.some((r) => String(r).toLowerCase() === 'admin');` + 注释（角色编码 ci 口径，'Admin' 变体同样视为超管，对齐 Rust eq_ignore_ascii_case）。
- 约 222（getAuth）：`is_admin: String(claims.role ?? '').toLowerCase() === 'admin'`（防御：claim 恒为本服务签发的 'admin'/'operator'，归一后比较）。
- 约 1891（users update）：`if (hadAdmin.length && !newCodes.some((c) => String(c).toLowerCase() === 'admin')) {`
- 约 1908（users update）：`newCodes.some((c) => String(c).toLowerCase() === 'admin') ? 'admin' : 'operator'`
- 约 2045（roles permissions PUT）：`if (String(rr[0].code).toLowerCase() === 'admin') throw new ApiError(403, 'admin 角色拥有全部权限，无需配置');`

（1660 createUser push、1833 import hasAdminRow 已 toLowerCase，不动。）

- [ ] **Step 2: 验证（回归）**

契约测试全绿（admin 登录/me/防零管理员/权限配置既有用例）；无 Rust 改动，无需 cargo test（提交前跑一次确认无意外）。

- [ ] **Step 3: 提交**

```bash
git add dev/api-server.js
git commit -m "fix: Node admin 判定 5 处改大小写不敏感比较（M8）"
```

---

### Task 9: M9a 文案对齐 Rust（Node 4 处）

**Files:**
- Modify: `dev/api-server.js`（categories create 约 782、roles create 约 2013/2020、users DELETE 约 1941、users import 约 1798）

**Interfaces:**
- Produces: 双端一致文案：`最多支持三级分类`（Rust categories.rs:125）/ `角色编码 {code} 已存在`（Rust rbac.rs:201/217）/ `不能删除自己`（Rust users.rs:646）/ 导入重复行 `用户名已存在`（Rust users.rs:192）。

- [ ] **Step 1: 写失败测试**

`dev/tests/run-tests.mjs` 追加（夹具按实际调整；删自己用 /api/auth/me 取 admin id）：

```js
r = await api('POST', '/api/categories', { name: '四级分类', parent_id: <三级分类id> });
check('三级下建分类文案', r.status === 400 && r.data.error === '最多支持三级分类', r.data);
r = await api('POST', '/api/roles', { code: 'admin', name: 'x' });
check('角色重名文案', r.status === 400 && r.data.error === '角色编码 admin 已存在', r.data);
const meR = await api('GET', '/api/auth/me');
r = await api('DELETE', `/api/users/${meR.data.id}`);
check('删自己文案', r.status === 400 && r.data.error === '不能删除自己', r.data);
r = await api('POST', '/api/users/import', { items: [{ username: 'admin', password: '123456' }] });
check('导入重复行文案', r.status === 200 && r.data.failed[0]?.reason === '用户名已存在', r.data);
```

- [ ] **Step 2: 运行确认 FAIL**

Expected: 4 条 FAIL（当前文案分叉：'最多三级分类' / '角色编码「x」已经有了，换个编码吧' / '不可删除当前登录用户' / '用户名「x」已存在'）。

- [ ] **Step 3: Node 改文案**

- 约 782：`'最多三级分类'` → `'最多支持三级分类'`。
- 约 2013 与 2020（ER_DUP_ENTRY 兜底）：`` `角色编码「${code}」已经有了，换个编码吧` `` → `` `角色编码 ${code} 已存在` ``。
- 约 1941：`'不可删除当前登录用户'` → `'不能删除自己'`。
- 约 1798（库内重复行）：`` `用户名「${username}」已存在` `` → `'用户名已存在'`（约 1813 ER_DUP_ENTRY 路径已是该文案，不动）。

- [ ] **Step 4: 验证**

新用例 PASS、全量绿（无 Rust 改动；提交前契约全量即可）。

- [ ] **Step 5: 提交**

```bash
git add dev/api-server.js dev/tests/run-tests.mjs
git commit -m "fix: Node 文案对齐 Rust（三级分类/角色重名/删自己/导入重复行）（M9）"
```

---

### Task 10: M9b 类型/解析分叉（Node：expectStr / readBody 422 / parsePaging +5）

**Files:**
- Create: 无新文件
- Modify: `dev/api-server.js`（readBody 约 144-150、parsePaging 约 170-171、新增 expectStr 工具约 280 附近、各写路由字段处）

**Interfaces:**
- Produces: `expectStrReq(v, label)`（必填 String：存在但非字符串 → 422 `${label}格式不正确`；undefined 保持原路径）与 `expectStrOpt(v, label)`（Option\<String\>：null/undefined → ''；非字符串 → 422）。Rust 侧 serde 自动 422，无需改动。

**适用面（裁定，已记账）:** 设计点名 username/code/name；一致地扩展到同实体写路由的 name 族字段（含 users display_name、batch-templates 模版名、units/categories/products/roles 的 name/code），避免同类分叉修一半。import 行内仅 username（设计点名）；categories/units/bt 导入行内字段与缺字段/null 类分叉记 wiki 残余清单，不属本批。

- [ ] **Step 1: 写失败测试**

`dev/tests/run-tests.mjs` 追加：

```js
r = await api('POST', '/api/products', { name: 123, category_id: <三级分类id>, product_type: 'count', unit: '<计数单位>' });
check('非字符串 name 422', r.status === 422, r);
r = await api('POST', '/api/users', { username: 123, password: '123456' });
check('非字符串 username 422', r.status === 422, r);
r = await api('POST', '/api/roles', { code: 123, name: 'x' });
check('非字符串 code 422', r.status === 422, r);
r = await api('POST', '/api/categories', { name: 456 });
check('非字符串分类名 422', r.status === 422, r);
// 损坏 JSON（api() 助手会 stringify，需裸 fetch）：
{
    const res = await fetch(BASE + '/api/products', { method: 'POST', headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` }, body: '{"name":' });
    check('损坏 JSON 422', res.status === 422);
}
r = await api('GET', '/api/units?page_size=+5');
check('page_size 接受 +5', r.status === 200 && r.data.length <= 5, r);
```

- [ ] **Step 2: 运行确认 FAIL**

Expected: 6 条 FAIL（当前：强转放行/静默 {} / 拒绝 +5）。

- [ ] **Step 3: Node 实现**

- 新增工具（checkPasswordLen 附近）：

```js
// serde String 口径：存在但非字符串 → 422（String() 强转绕过校验，与 Rust serde 反序列化失败 422 形成类别分叉）。
// 缺字段保持既有路径（必填→空→400 / 可选→''），与 Rust missing-field 422 的残余分叉记 wiki 风险清单
function expectStrReq(v, label) {
    if (v !== undefined && typeof v !== 'string') throw new ApiError(422, `${label}格式不正确`);
    return v === undefined ? '' : v;
}
function expectStrOpt(v, label) {
    if (v !== undefined && v !== null && typeof v !== 'string') throw new ApiError(422, `${label}格式不正确`);
    return v === undefined || v === null ? '' : v;
}
```

- readBody `req.on('end')`：空 body 保持 `resolve({})`（GET/DELETE 无体依赖此路径；Rust 空体 422 残余分叉记 wiki）；JSON.parse catch 改 `reject(new ApiError(422, '请求体 JSON 格式不正确'))`。
- parsePaging 约 170-171：正则 `/^\d+$/` → `/^\+?\d+$/`，注释更新（Rust i64::parse 接受前导 +；"10.0"/"1e3" 仍拒绝）。
- 应用点（替换现有 `String(x ?? '')` 强转）：users create（username→expectStrReq '用户名'、display_name→expectStrOpt '显示名'）、users update（display_name→expectStrOpt）、users import（行前循环 `items.forEach((it) => expectStrReq(it.username, '用户名'))`）、categories create（name→'分类名称'）、products create/update（name→'商品名称'）、units create/update（name→'名称'）、roles create（code→'角色编码'；name 既有内联 422 检查保留）、roles PUT（name→'角色名称'）、validateBtTemplate（name→'模版名称'）。

- [ ] **Step 4: 验证**

新用例 PASS、全量绿。注意：expectStrReq/Opt 返回值仍须走原有 trim/长度校验链（只替换类型守卫，不改后续逻辑）。

- [ ] **Step 5: 提交**

```bash
git add dev/api-server.js dev/tests/run-tests.mjs
git commit -m "fix: Node 非字符串字段 422、损坏 JSON 422、parsePaging 接受 +5（M9）"
```

---

## 收尾（全部任务后）

- [ ] 全量回归：`cd backend && cargo test` + `MYSQL_BIN=/tmp/mysql-wrap.sh node dev/tests/run-tests.mjs`（用例数 ≥ 82 + 本批新增）。
- [ ] 全分支 fresh-reviewer 审查（executing-plans 收尾流程）。
- [ ] 批次 2（前端）/批次 3（测试+文档）另行出计划；wiki 风险清单补记本计划 Review Focus 所列残余分叉（批次 3 文档任务承接）。
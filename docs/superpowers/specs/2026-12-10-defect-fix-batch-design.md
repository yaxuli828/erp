# 缺陷修复批次设计（2026-12-10）

## 意图与背景

全项目排查（openspec-explore）发现 1 个越权漏洞、系统性双端契约漂移、若干边界缺陷。用户确认按 H1 → H3 → H2 → 中严重度顺序修复，H2 选**方案 1：全量同步 Node 版**并补契约测试。

## 目标 / 非目标

**目标**：消除高严重度缺陷；中严重度按模块修复；Node 与 Rust 契约重新对齐且测试可拦截漂移。
**非目标**：低严重度 14 项（toast 清理、审计扩展、可访问性等）本批次不动；不重构架构；不改变接口对外形状。

## 约束

- 双后端契约一致是既有约定（dev/api-server.js 文件头声明），修 Rust 必须同步 Node。
- 契约测试跑在独立库 erp_test，只打 Node 实现；本批次补文案断言使其具备拦截漂移能力（仍不双端比对，成本考虑）。
- 修复不引入新权限点、不改表结构。

## 修复项

### H1 批次模版数据范围越权（backend + Node）

`routes/batch_templates.rs` 的 get_one / update / remove / bound_products / set_products 补 `data:batch_template:own` 校验：scope=own 时目标模版 created_by 必须为当前用户，否则 403（不泄漏存在性用 404 更稳妥——**定：返回 404**，与"看不到"语义一致）；scope=none 时 list 已返回空，写接口同样 404。Node 版逐处同步。集成测试补 own 越权用例。
（units convert 只查登录态：单位为全局资源，**维持现状**，在代码注释说明。）

### H3 导入预览与后端口径统一（前端）

- `unitsImport.js` / categories `validateCategories`：库内已存在从 warning 改为 **error（阻断提交）**，文案「单位 X 已存在，请删除后重新导入」与后端失败语义一致；补名称 ≤64、别名 ≤255 长度校验（与后端同口径，Unicode 码点计数）。
- `ImportModal.svelte`：`handleFile` 加请求序号 reqSeq，过期解析结果丢弃。
- users 页 validateUsers 同步检查（用户导入后端对已存在用户名判失败，前端若为警告同改）。

### H2 契约全量同步（dev/api-server.js + 测试）

以 Rust 为准逐处对齐：
1. **别名留空=名称**：create/update/import 三处回填（数据分叉，最优先）。
2. **错误文案**：单位重名、用户重名、分类重名、角色 code/name 校验合并文案、权限态非法文案、商品单位不匹配（POST 路径）、500 统一「数据库操作失败」——共约 10 处，逐条对照 Rust 文案。
3. **权限校验顺序**：units PUT/DELETE、batch-templates /:id/products 改为先 requirePerm 后查库（403 优先于 404）。
4. **类型拒绝**：非字符串 password/username 返回 422（serde 口径）；convert qty 非数字返回 422（现状 NaN→200 result=null）。
5. **分页容差**：parsePaging 改严格整数解析（拒绝 "10.0"/"1e3"）。
6. **register 降级**：提交成功后回包查询失败仍返回 token（与 Rust 一致）。
7. **方法约束**：/convert、/me、/bootstrap 校验方法（405）；未知路由返回空体 404。
8. **Node 自身缺陷**：bcrypt 改异步（bcryptjs 有 async API）、readBody 加体积上限（默认 2MB、import 10MB）、JWT 比较改常量时间、无 exp token 拒绝、withAdminLock 释放失败记日志。

**契约测试补强**（dev/tests/run-tests.mjs）：
- 修过期断言（系统单位 PUT 应为 403）；
- 补分页、convert、multi_unit、RBAC 403/own 范围、token 吊销、导入 failed 文案断言用例；
- 去硬编码：socket 路径/端口/账号从环境变量读，默认值兼容本机 docker；失败路径清理 erp_test 与进程。

### 中严重度（Rust + Node 同步）

| 项 | 修法 |
|---|---|
| 商品删除无事务 | products.remove 包事务（删条码+删商品） |
| 编码取号事务外 | 取号移入事务内（失败随事务回补不了序号但不再额外烧号；跳号仍可能但仅限事务失败，接受） |
| LIKE 通配符 | 搜索 q 转义 `%` `_` `\`（products、batch_templates、units、categories、users 统一加 escape 工具函数） |
| 密码口径 | check_password_len 改对**原始串**校验（trim 仅用于报错文案），注册/创建/改密/导入统一 |
| unit_type 校验 | units create/import 的 unit_type 比较前 trim |
| 角色 admin 大小写 | users.rs Rust 侧比较改 `eq_ignore_ascii_case`（三处统一） |
| rbac 并发 500 | delete_role 包事务；set_role_perms 的 1452 映射 400「角色不存在或已被删除」 |
| 部署缺省 | ERP_ENV 比较改大小写不敏感且接受 production/prod；production 下 CORS_ORIGIN 未配置则拒启 |
| 前端 roles 页 | load() 拆开 users 页模式（permissions 403 不连坐 roles 列表） |
| saveBind 过期回填 | batch-templates 保存路径纳入 pickerReqSeq 守卫 |
| maintenance toast 双渲染 | 外层条件补排除 showEdit |
| roles savePerms | 补 `if (saving) return` 再入守卫 |

## 实施顺序与验证

1. H1 + 中严重度 Rust 项（同文件顺手改）→ cargo test
2. H3 前端 + 中严重度前端项 → vite build + 浏览器验证导入流程
3. H2 Node 全量同步 → run-tests.mjs 全绿
4. 每步中文提交；全部完成后更新 openspec/specs 对应条目（batch-template 越权语义、unit alias 默认已有）与 wiki 09 风险清单勾销

## 风险

- 契约测试补强可能暴露更多历史漂移，工作量以实测为准。
- 「已存在=阻断」改变导入交互（原为警告跳过），需用户可感知——文案写清楚。
- 编码跳号无法完全消除（原子取号语义决定），接受并在注释说明。
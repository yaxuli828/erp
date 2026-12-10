# 缺陷修复第二轮设计（2026-12-10）

## 意图与背景

第一轮排查与修复批次已完成（H1 越权、导入口径、Node 契约全量同步、中严重度 Rust/前端项，7 commits 已推送）。第二轮按用户要求**全量重扫**（3 路 Explore 并行：Rust 后端 / Node 镜像与测试体系 / 前端与文档），产出新高严重度 3 项、中严重度约 12 项、低严重度约 14 项、文档漂移 3 处、测试缺口 12 类。

用户确认：按「高+中（双端）→ 前端 → 测试+文档」三批次推进，**高严重度先行**。

## 目标 / 非目标

**目标**：消除第二轮新发现的高严重度缺陷；中严重度按批次修复并保持双端契约一致；测试补到能钉住本批次修复。
**非目标**：不做第一轮已明确搁置的低严重度大项（弹窗焦点陷阱/可访问性整体改造、sqlx 编译期校验、权限缓存架构）；不重构模块划分；不改接口对外形状。

## 约束

- 双后端契约一致是既有约定：修 Rust 必须同步 dev/api-server.js。
- 不新增权限点、不改表结构（H2 的占用检查用查询实现，不加外键）。
- 中文注释、中文提交；每任务验证后提交。
- 环境：node 需 `export PATH="$HOME/.local/node-v26.14.0-darwin-arm64/bin:$PATH"`；cargo 需 `export PATH="$HOME/.local/rust/bin:$HOME/.local/cargo-home/bin:$PATH"`；契约测试用 `MYSQL_BIN=/tmp/mysql-wrap.sh`（docker 包装）。

## 修复项

### 批次 1A：高严重度（先行）

**H1 主写路径死锁环（Rust + Node）**
- 现状：units remove/update 锁序「单位行 → products 行」（units.rs:211-243, 275-299）；products update 锁序「分类 → 单位 → 商品自身行」（products.rs:629-682）。并发时 T1 持单位等商品、T2 持商品等单位 → 1213/1205，主写路径无 is_deadlock 映射 → 500。`validate_unit_chain`（products.rs:148-167）按用户输入顺序逐个 FOR UPDATE 单位，两条链单位顺序相反即成环。
- 修法：
  1. `validate_unit_chain` 锁单位前对 from/to 去重排序，统一锁获取顺序；
  2. units remove/update 的 products 占用检查与 products update 的单位锁顺序统一（占用检查只读不加 FOR UPDATE 商品行，或统一「先商品后单位」锁序——以代码实际为准选定一种并注释）；
  3. 主写路径（products create/update/remove、units update/remove、batch_templates 写）统一接 `is_deadlock` → 409「操作冲突，请重试」（与 import 路径口径一致）。
- Node 同步：api-server.js 对应路径同样处理（Node 无显式锁序，主要补死锁映射与链锁排序）。

**H2 单位删除/改名漏查 product_units 引用（Rust + Node）**
- 现状：units.rs:234-243（update 占用检查）、290-299（remove）只查 `products.unit`；迁移 20261209000033 对 `product_units.from_unit/to_unit` 建 RESTRICT 外键 → 链中单位被改名/删除时 1452 → 500。
- 修法：占用检查 SQL 补 `UNION`/`OR EXISTS` 查 `product_units`（from_unit=? OR to_unit=?），命中返回 400「单位被商品多单位链引用，请先解除相关商品的多单位配置」；Node 同步。

**H3 绑定弹窗二次打开勾选不重置 + 确认静默丢失（前端）**
- 现状：ProductPickerModal 的 checked/checkedInfo 仅 onMount 初始化一次；父页 `{#if showPicker}` 只在 false→true 重建。弹窗未关时点另一行「绑定商品」，组件不重建 → 显示旧勾选；点确定被 `pickerInitSeq !== pickerReqSeq` 守卫静默 return。
- 修法：
  1. ProductPickerModal 加 `key={pickerReqSeq}`（或打开前强制重建），保证每次打开按新 selected 初始化；
  2. saveBind 守卫命中时 showToast 提示「绑定目标已变更，请重新选择」而非静默。

### 批次 1B：中严重度（Rust + Node 双端）

| 项 | 修法 |
|---|---|
| M1 register 降级回包 user:null | Node 降级构造与 Rust 同形兜底对象（id/username/display_name/role:'admin'/roles:['admin']/permissions:[]/is_admin:true） |
| M2 users import 密码口径 | Rust users.rs:187 改调 check_password_len（原始串码点 6–72）；Node 已正确，核对即可 |
| M3 products 字段长度 | name/spec/brand ≤128、barcode ≤64（码点）校验，超长 400 |
| M4 取号行锁过久 | 取号移出事务（接受跳号，注释说明）或独立短事务——以改动最小者为准 |
| M5 AdminLock | create 用户改条件取锁（role_ids 含 admin 才取），与 import 口径统一 |
| M6 f64 无穷值 | qty/gross_weight/tare_weight/convert qty 加 is_finite 检查 |
| M7 products.remove 竞态 | 锁自身行 + rows_affected 判定；CASCADE 静默解绑加注释说明（不改语义） |
| M8 Node admin 大小写 | 4 处 `includes('admin')`/`=== 'admin'` 改 toLowerCase 后比较 |
| M9 文案/类别分叉 | categories create「最多支持三级分类」；roles 重名「角色编码 x 已存在」；users DELETE「不能删除自己」；users import 重复行「用户名已存在」；非字符串 username/code/name → 422；损坏 JSON body → 422；parsePaging 接受 "+5"（与 Rust i64::parse 一致） |

### 批次 2：前端（中+低）

- M10 ImportModal 重选同一文件：onchange 解析后清 `e.target.value`
- M11 登录页注册密码校验改原始串码点 6–72（去 trim），修正注释
- M12 toastTimer 卸载清理（`$effect` 返回 cleanup，8 处）；maintenance loadUnits 加 seq 守卫 + 失败 toast
- 低项纳入：ImportModal querySelector 改 bind:this；ProductPickerModal 删 totalPages 死代码；users 角色 $effect 依赖收窄
- 低项记录不动（写入 wiki 风险清单）：弹窗焦点陷阱/Esc、xlsx 依赖公告、adapter-static 评估、jsconfig

### 批次 3：测试 + 文档

测试补（按风险优先级，只补 6 类）：
1. batch-templates 端点覆盖（list/create/get/update/delete/bind + 数据范围 404）
2. 零管理员防护（最后管理员 DELETE/PUT 400）
3. register 降级回包形状（钉住 M1）
4. 单位被多单位链引用时删除/改名 400（钉住 H2）
5. 多单位链内容回读 + 换算
6. 非字符串字段 422 / 损坏 JSON 422（钉住 M9）

其余测试缺口（登录限速、audit_logs、并发测试、parse.test 扩展等）记入 wiki 09 风险清单。

文档：
- openspec/specs/unit-management/spec.md:52「已存在=警告跳过」→ 错误阻断
- openspec/specs/category-management/spec.md:45 同上
- openspec/specs/batch-template/spec.md:44-46「保存按钮禁用」措辞与实现对齐
- docs/wiki/09 风险清单补第二轮遗留低项与测试缺口

## 实施顺序

1. 批次 1A（H1/H2 Rust + Node 同步）→ cargo test + 契约测试
2. 批次 1B（中严重度双端）→ cargo test + 契约测试
3. 批次 2（前端）→ vite build + 浏览器验证
4. 批次 3（测试+文档）→ 全量回归
每步中文提交；全部完成后更新 wiki 风险清单。

## 风险

- H1 锁序统一涉及多文件事务改动，需并发测试验证（契约测试无并发用例，以代码审查+注释钉住为主，补一个双连接并发冒烟脚本可选）。
- M4 取号移出事务会扩大跳号窗口（原注释已接受跳号），影响可忽略。
- H3 的 key 重建方案需浏览器验证两种打开路径。
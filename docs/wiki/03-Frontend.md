# 03 · 前端（SvelteKit 5）

源码位置：[frontend/src/](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src)。Svelte 5 runes 模式（`$state` / `$derived` / `$props` / `$bindable` / class `$state`）。

## 1. 路由结构

```
src/routes/
├── +layout.js                 # ssr=false, prerender=false → 纯客户端 SPA
├── login/+page.svelte         # 登录 / 初始注册（bootstrap）
└── (app)/                     # 鉴权路由组（共享导航布局）
    ├── +layout.svelte         # 会话引导 + 权限门控导航栏 + 退出
    ├── +page.svelte           # 仪表盘（占位）
    ├── products/
    │   ├── maintenance/+page.svelte   # 商品维护（分类树 + 商品表 + 增改弹窗）
    │   ├── units/+page.svelte         # 单位维护（CRUD + 导入）
    │   ├── categories/+page.svelte    # 分类维护（三级树 CRUD + 导入）
    │   └── batch-templates/+page.svelte # 批次模版（CRUD + 属性编辑 + 绑定商品）
    ├── users/+page.svelte     # 用户管理（CRUD + 导入 + 角色分配）
    └── roles/+page.svelte     # 角色管理（CRUD + 三态权限配置弹窗）
```

## 2. 会话与鉴权链路

```mermaid
sequenceDiagram
    autonumber
    participant U as 用户浏览器
    participant L as (app)/+layout.svelte
    participant S as session 单例<br/>session.svelte.js
    participant API as 后端 /api/auth/me
    participant PG as 业务页面

    U->>L: 访问任意 (app) 页面
    L->>L: getToken()（localStorage erp_token）
    alt 无 token
        L-->>U: goto('/login')
    else 有 token
        L->>API: GET /api/auth/me（Bearer）
        alt 401 / 请求失败
            API-->>L: 401
            L-->>U: goto('/login')
        else 成功
            API-->>L: UserInfo（含 permissions/is_admin）
            L->>S: session.setMe(user)
            L-->>U: 渲染导航（menu:* 门控）
            PG->>S: session.can('btn:...') 控制按钮/列显隐
        end
    end
```

文字版步骤：

1. **+layout.js**：`export const ssr = false` —— 所有页面只在浏览器渲染。
2. **(app)/+layout.svelte** `onMount`：无 token → `goto('/login')`；有 token → `GET /api/auth/me` → `session.setMe(user)` 后渲染导航，否则跳登录。401/网络错误统一回登录页。
3. **导航门控**：每个菜单项包在 `{#if session.can('menu:xxx')}` 内（含父级 `menu:products`、`menu:permission` 聚合判断）。
4. **页面级兜底**：401 由 api.js 统一跳登录页；各业务页 `load()` 遇 **403 不再 `goto('/')`**——若用户无首页权限，布局守卫会把 ta 弹回本页，而本页数据接口再次 403，形成**无限重定向循环**；改为页内红色提示（如「没有查看分类的权限（menu:categories），请联系管理员开通」），加载成功后清除旧错误提示。

### session（[lib/session.svelte.js](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/session.svelte.js)）

全局单例 class（Svelte 5 class `$state` 模式）：

```js
class Session {
  user = $state(null);  perms = $state([]);  is_admin = $state(false);
  setMe(u); clear();
  can(code) { return this.is_admin || this.perms.includes(code); }  // 核心门控函数
}
export const session = new Session();
```

### api 封装（[lib/api.js](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/api.js)）

- token 存 localStorage，键 `erp_token`（`getToken/setToken/clearToken`）。
- `api(path, options)`：自动附 `Content-Type` 与 `Authorization: Bearer`；
  - **401**：全局统一处理——清除 token + 清空 session（权限/用户态残留一并消除）+ 去抖 `goto('/login')`（并发多个 401 只跳转一次；已在登录页时不跳转，如登录失败的 401）；同时抛 `err.status=401` 供页面 toast；
  - 非 2xx：抛后端 `{"error": msg}` 中的消息，附 `err.status`；
  - 204 返回 `null`，其余 `res.json()`；
  - **超时与取消区分**：默认 15s 超时（`API_TIMEOUT_MS`，可经 `options.timeout` 覆盖）；调用方 `options.signal` 主动取消时透传其 abort 原因，**不报超时文案**（超时标志位区分两种 abort 来源）；传入**已中止**的 signal 时入口直接拒绝，不发出请求。

## 3. 登录页（[routes/login/+page.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/routes/login/+page.svelte)）

- `onMount` 先查 `GET /api/auth/bootstrap`：`needs_init=true` 时显示「创建首个管理员」表单（用户名/密码/确认密码，密码 ≥6 位），提交走 `/api/auth/register`；否则显示普通登录表单走 `/api/auth/login`。
- 登录/注册按钮为 `type="submit"`（走 form onsubmit），原生 `required`/`minlength` 校验与回车提交行为一致；**`submit()`/`register()` 首行有 `if (loading) return` 守卫**——按钮 disabled 不阻断输入框回车触发的隐式提交，无守卫可重复发请求。
- **注册提交前预检**（与后端 register 校验顺序一致）：用户名 trim 后非空且 ≤64 **字符**（码点 `[...s].length`，对齐 Rust `chars().count()`）、密码 trim 后 ≥6 且原始 ≤72 **字节**（`byteLen`=TextEncoder，bcrypt 72 字节截断）。
- 成功后 `setToken(res.token)` → `goto('/')`。错误用轻量 toast 提示。

## 4. 共享组件（src/lib/）

### DataTable（[lib/DataTable.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/DataTable.svelte)）

通用表格，所有列表页复用：

- props：`columns`（`[{key, label, perm?, fixedLast?}]`）、`rows`、`storageKey`、`renderCell` snippet、`colsPerm`（列设置齿轮按钮的权限码）、`indexOffset/showIndex/emptyText`。
- **列配置持久化**：显示/顺序存 localStorage，键 `erp_<storageKey>_columns_<username>`（从 JWT payload 解出用户名，按账号隔离）；合并策略 = 保留已存顺序 + 新列追加 + 已删列丢弃。
- **列拖拽排序**：`ondragstart` 必须调用 `e.dataTransfer.setData()`——Firefox 要求 dragstart 中 setData 才能启动拖拽，否则列排序在 FF 完全失效。
- **列权限**：`def.perm` 非空时经 `session.can(def.perm)` 过滤（配合 `data:<page>:col:<field>` 权限点）；空态行的 colspan 按**实际渲染列数**（shownCols，已扣权限过滤与隐藏列）计算。
- 列设置弹窗支持勾选 + 拖拽排序（HTML5 drag）。

### Combobox（[lib/Combobox.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/Combobox.svelte)）

可搜索下拉选择框：`items: [{value, label, text?, disabled?}]`，`value` 双向绑定；`label` 用于下拉展示（分类树缩进），`text` 为选中后回填的纯文本；`disabled` 项灰色不可选（仅展示层级，如商品挂分类时的一/二级分类）；支持输入过滤、回车选第一个可选项、Esc 关闭；菜单 `position: fixed` 视口坐标定位（脱离滚动容器 overflow 裁切，空间不足自动向上弹出）；右侧 SVG 下拉箭头（展开旋转 180° 变蓝）。

### ImportModal（[lib/ImportModal.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/ImportModal.svelte)）

通用 Excel 导入弹窗，流程：**拖拽/选择文件 → 表头校验 → 页面 validate 回调解析 → 预览计数 → 提交 → 失败数据可下载**。**全部弹窗 overlay 根元素一律拦 `dragover`/`drop` 并 preventDefault**（ImportModal + DataTable 列设置 + users/roles×2/categories×2/maintenance×2/units 表单与删除确认，共 10 处；批次模版页的新增/编辑与绑定商品弹窗同样套用该约定）——弹窗打开时覆盖全屏，文件拖到可放置区以外会被浏览器默认行为劫持（导航到 file:// 或触发下载，SPA 状态全丢）；dropzone 自身的 drop 处理在 target 阶段先行，冒泡拦截互不影响。

- props：`headers/example/templateName`（模板）、`existing`（已存在键集合）、`validate(rows, existing) → {items, errors, warnings, problems}`、`submit(items, opts) → Promise<{created, failed}>`（opts 透传给 api()；**导入提交传 4 倍默认超时 60s**，避免大批量整体事务误判超时后重提）、`onclose`。各页 submit 回调（submitUsers/submitCategories/submitUnits）须接收并展开 opts。
- 表头校验：必须包含模板全部表头（顺序不限，名称↔name、别名↔alias 互为别名），否则判为「用错模板」。**约定：各页 validate 回调的表头识别必须与弹窗别名一致**（分类页 `validateCategories` 同时认 `名称`/`name`、`上级分类`/`parent`）——否则用户改用英文表头时弹窗放行、validate 却定位不到列，兜底逻辑会把表头行当数据行提交。
- 提交后若有失败行，显示「下载失败数据」按钮（原表头 + 失败原因列）。

### importCommon（[lib/importCommon.js](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/importCommon.js)）

- `readSheetRows(file)`：`xlsx` 动态 import，读第一个 sheet 为二维数组。
- `downloadTemplate(headers, example, filename)` / `downloadProblemFile(headers, problems, filename)`：浏览器端生成 xlsx 下载。

### unitsImport（[lib/unitsImport.js](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/unitsImport.js)）

- `parseUnitRows(rows, existing)`：单位行解析——表头定位（名称/name、别名/alias）、必填名称、文件内重复（报错）、库内已存在（warning 但仍提交）。返回 `{items, errors, warnings, problems}`。**文件内/库内重复均按大小写不敏感判定**（`toLowerCase()` 键，对齐后端 ci 去重与唯一键；`existing` 由单位页以小写构建）。被单位页和 `frontend/tests/parse.test.mjs` 共用。

### ProductPickerModal（[lib/ProductPickerModal.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/ProductPickerModal.svelte)）

商品复选选择器（公共组件，页面可复用）：上方 = 搜索框 + 「查看已选（N）」按钮（弹窗上层小面板，可单个删除已选项）；中部 = 左侧树型分类（全部分类 + 三级树，选中过滤，叶子精确匹配）/ 右侧带表头商品列表（复选框列 + 表头全选本页，**服务端分页** `GET /api/products?page=&page_size=`）；底部 = 取消 / 确定。

- props：`open`（$bindable 显隐）、`title`、`selected`（初始已选 id 数组）、`selectedInfo`（已选项名称/编码映射，回显已选面板用，缺省显示"商品#id"兜底）、`disabledIds`（禁用勾选的商品 id 集合，行尾灰标签 `disabledText`）、`confirmText`、`onconfirm(ids) => Promise`（**调用方负责保存，成功时自行关窗**；抛错则保持弹窗并组件内 toast）、`onclose`。
- 组件内部自治：自取分类树与商品列表；勾选集合跨页/过滤保持；请求序号防竞态；确定按钮在途守卫。
- 接入示例：批次模版页 `{#if showPicker}` 条件渲染（每次打开重新初始化，避免陈旧状态）。

### PermConfig（[lib/PermConfig.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/PermConfig.svelte)）

角色权限配置组件（角色管理页弹窗内）：

- 左侧菜单树（一级/二级，由 `parent_code` 组装），选中节点后右侧展示 **菜单/按钮/数据** 三块权限点。
- 每个权限点三态单选：有权(allow) / 无权(none) / 禁止(deny)；`states` 为 `$bindable` 的 `{code: state}` 映射，由页面提交给 `PUT /api/roles/{id}/permissions`。
- 子孙菜单聚合：选中父节点时 `nodeMenus` 递归收集子孙，按钮/数据权限随集合显示。

## 5. 业务页面要点

| 页面 | 要点 |
|---|---|
| 商品维护 | 左侧分类树（展开/收起）过滤右侧商品表；新增/编辑弹窗按计重/计数分入口（按钮权限 `btn:maintenance:create_weight|create_count`）；**分类选择展示完整树状层级（缩进），一/二级灰色不可选，仅三级可选**（商品只能挂三级分类，后端同校验）；编辑时先 `GET /api/products/{id}` 拉全部条码；**编辑保存的 PUT 必须回传 `product_type`**（后端 `ProductInput` 必填字段，更新时不改写该列但缺省会 422）；分类/搜索加载带请求序号防竞态；**分类与商品的错误提示分开**（`catError`/`error` 两个变量——两请求并发，共享变量时后完成的成功加载会误清先完成的 403 提示） |
| 单位维护 | 标准 DataTable + 增改弹窗 + ImportModal（`parseUnitRows`）；列全部挂 `data:units:col:*` 列权限 |
| 分类维护 | 三级树 CRUD；弹窗选上级用 Combobox（label 按层级缩进）；导入 `validateCategories` 表头识别与 ImportModal 别名对齐（名称/name、上级分类/parent），**文件内/库内重复按大小写不敏感判定**（`name\|parent` 小写键，`existing` 同口径小写构建，对齐后端 ci 去重） |
| 批次模版 | 列表（名称/备注/属性数/绑定商品数/审计字段）+ 搜索 + 客户端分页；操作列：复制（`btn:batch_template:create` 门控）/ 编辑 / 绑定商品 / 删除——**复制**拉取源模版详情后以"新增"表单打开（名称加" 副本"后缀避开唯一名，保存走 POST 创建，绑定关系不复制）；新增/编辑 xwide 弹窗：基本信息 + 属性动态行（类型下拉/必填开关/上移下移/删除），枚举类型候选值**逐个添加** chip（可单删/上下移），默认值控件随类型联动（image/video 置灰提示不支持）；保存预检对齐后端口径（码点长度/属性名非空不重复/enum ≥1 候选值）；**绑定商品用公共组件 ProductPickerModal**：打开前 `GET /{id}/products` 构造初始已选（本模版绑定）与禁用集合（他模版占用，`bound_template_id`），确定时 `PUT /{id}/products` 全量保存（取消不改动），他绑商品禁用复选；删除有在途守卫，后端 400 保护文案直接 toast；**详情加载失败时禁止保存**（防属性区空态误提交清空既有属性）；操作列按钮按 `btn:batch_template:*` 门控 |
| 用户管理 | 用户表 + 角色分配（多选 role_ids）+ 导入；`load()` **分开请求** `/api/users` 与 `/api/roles`——账号可能仅有用户菜单权限，角色接口 403 时降级（`rolesOk=false`：角色区按场景提示，编辑保存**不带 role_ids** 防止误清已有角色，**新建用户被拦截**防止静默创建无角色用户），用户列表照常展示。`rolesOk` **初始值必须为 false**（先 users 后 roles 的加载顺序下，初始 true 会在 roles 响应慢的窗口期误发空 role_ids）。**编辑弹窗早于 roles 就绪打开的竞态兜底**：`startEditUser` 对空 roles 求值得 `role_ids: []`，故 `$effect` 在「弹窗打开且 rolesOk」后用该用户现有角色**重算勾选**（`rolesTouched` 标记用户手动改动，改动后不再覆盖）——堵住"弹窗先开、保存后到"仍误清空角色镜像变体。**保存/导入前预检**（与后端同口径）：用户名/显示名 trim 后 ≤64 **字符**（码点 `[...s].length`，对齐 Rust `chars().count()`）、密码 trim 后 ≥6 且 ≤72 **字节**（`byteLen`=TextEncoder，bcrypt 72 字节截断；**新建与编辑改密两条路径都校验**，后端 update 走同一 `check_password_len`）。**导入文件内/库内重复均按大小写不敏感判定**（`toLowerCase()` 后比对，对齐后端 `to_lowercase` 去重与 ci 唯一键；`existing` 集合亦以小写构建）。`saveUser` 首行有 `if (saving) return` 守卫（按钮 disabled 不阻断回车隐式提交） |
| 角色管理 | 角色表 + 新建/编辑弹窗 + PermConfig 权限配置弹窗（admin 角色禁配） |

**列表分页通用约定**：用户/单位/角色三页的前端分页在 `$effect` 中钳制页码——删除/导入导致列表变短时自动回到最后一页，防止停在越界页显示空白。

**防重复提交通用约定**：各页保存函数（saveUser/saveRole/save/ saveCat/saveAdd/saveEdit）首行均有 `if (saving) return`（maintenance 编辑为 `editSaving`）守卫——弹窗按钮 `disabled={saving}` 不阻断输入框回车触发的隐式 form 提交，无守卫连按回车可发重复请求（maintenance 创建商品无后端去重兜底，会直接产生重复商品）。**删除类操作同样有在途守卫**（deleteUser/deleteRole/deleteProduct/remove/**confirmDelete（分类）/批次模版删除** 各页，`if (xxDeleting) return` + finally 复位）——请求在途双击会让第二个 DELETE 返回 404，假错误 toast 覆盖成功提示误导用户。

## 6. 构建与代理

```mermaid
flowchart LR
    B["浏览器 :5173"] -- "/api/*" --> V["Vite dev server<br/>proxy → http://localhost:8080"]
    V --> AX["Axum 后端 :8080"]
    B -- "静态资源 / SPA 路由" --> V
```

- `npm run dev`：`vite dev --port 5173 --host`；[vite.config.js](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/vite.config.js) 将 `/api` 代理到 `http://localhost:8080`（免 CORS）。
- `npm run build`：adapter-auto；`npm run preview`：4173 预览。
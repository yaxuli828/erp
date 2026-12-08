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
    │   └── categories/+page.svelte    # 分类维护（三级树 CRUD + 导入）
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
4. **页面级兜底**：各业务页 `load()` catch 中 `e.status===401 → goto('/login')`、`403 → goto('/')`。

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
  - 204 返回 `null`，其余 `res.json()`。

## 3. 登录页（[routes/login/+page.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/routes/login/+page.svelte)）

- `onMount` 先查 `GET /api/auth/bootstrap`：`needs_init=true` 时显示「创建首个管理员」表单（用户名/密码/确认密码，密码 ≥6 位），提交走 `/api/auth/register`；否则显示普通登录表单走 `/api/auth/login`。
- 成功后 `setToken(res.token)` → `goto('/')`。错误用轻量 toast 提示。

## 4. 共享组件（src/lib/）

### DataTable（[lib/DataTable.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/DataTable.svelte)）

通用表格，所有列表页复用：

- props：`columns`（`[{key, label, perm?, fixedLast?}]`）、`rows`、`storageKey`、`renderCell` snippet、`colsPerm`（列设置齿轮按钮的权限码）、`indexOffset/showIndex/emptyText`。
- **列配置持久化**：显示/顺序存 localStorage，键 `erp_<storageKey>_columns_<username>`（从 JWT payload 解出用户名，按账号隔离）；合并策略 = 保留已存顺序 + 新列追加 + 已删列丢弃。
- **列权限**：`def.perm` 非空时经 `session.can(def.perm)` 过滤（配合 `data:<page>:col:<field>` 权限点）。
- 列设置弹窗支持勾选 + 拖拽排序（HTML5 drag）。

### Combobox（[lib/Combobox.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/Combobox.svelte)）

可搜索下拉选择框：`items: [{value, label, text?}]`，`value` 双向绑定；`label` 用于下拉展示（分类树缩进），`text` 为选中后回填的纯文本；支持输入过滤、回车选第一项、Esc 关闭。

### ImportModal（[lib/ImportModal.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/ImportModal.svelte)）

通用 Excel 导入弹窗，流程：**拖拽/选择文件 → 表头校验 → 页面 validate 回调解析 → 预览计数 → 提交 → 失败数据可下载**。

- props：`headers/example/templateName`（模板）、`existing`（已存在键集合）、`validate(rows, existing) → {items, errors, warnings, problems}`、`submit(items) → Promise<{created, failed}>`、`onclose`。
- 表头校验：必须包含模板全部表头（顺序不限，名称↔name、别名↔alias 互为别名），否则判为「用错模板」。
- 提交后若有失败行，显示「下载失败数据」按钮（原表头 + 失败原因列）。

### importCommon（[lib/importCommon.js](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/importCommon.js)）

- `readSheetRows(file)`：`xlsx` 动态 import，读第一个 sheet 为二维数组。
- `downloadTemplate(headers, example, filename)` / `downloadProblemFile(headers, problems, filename)`：浏览器端生成 xlsx 下载。

### unitsImport（[lib/unitsImport.js](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/unitsImport.js)）

- `parseUnitRows(rows, existing)`：单位行解析——表头定位（名称/name、别名/alias）、必填名称、文件内重复（报错）、库内已存在（warning 但仍提交）。返回 `{items, errors, warnings, problems}`。被单位页和 `frontend/tests/parse.test.mjs` 共用。

### PermConfig（[lib/PermConfig.svelte](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/PermConfig.svelte)）

角色权限配置组件（角色管理页弹窗内）：

- 左侧菜单树（一级/二级，由 `parent_code` 组装），选中节点后右侧展示 **菜单/按钮/数据** 三块权限点。
- 每个权限点三态单选：有权(allow) / 无权(none) / 禁止(deny)；`states` 为 `$bindable` 的 `{code: state}` 映射，由页面提交给 `PUT /api/roles/{id}/permissions`。
- 子孙菜单聚合：选中父节点时 `nodeMenus` 递归收集子孙，按钮/数据权限随集合显示。

## 5. 业务页面要点

| 页面 | 要点 |
|---|---|
| 商品维护 | 左侧分类树（展开/收起）过滤右侧商品表；新增/编辑弹窗按计重/计数分入口（按钮权限 `btn:maintenance:create_weight|create_count`）；编辑时先 `GET /api/products/{id}` 拉全部条码 |
| 单位维护 | 标准 DataTable + 增改弹窗 + ImportModal（`parseUnitRows`）；列全部挂 `data:units:col:*` 列权限 |
| 分类维护 | 三级树 CRUD；弹窗选上级用 Combobox（label 按层级缩进） |
| 用户管理 | 用户表 + 角色分配（多选 role_ids）+ 导入；`load()` 并行拉 `/api/users` 与 `/api/roles` |
| 角色管理 | 角色表 + 新建/编辑弹窗 + PermConfig 权限配置弹窗（admin 角色禁配） |

## 6. 构建与代理

```mermaid
flowchart LR
    B["浏览器 :5173"] -- "/api/*" --> V["Vite dev server<br/>proxy → http://localhost:8080"]
    V --> AX["Axum 后端 :8080"]
    B -- "静态资源 / SPA 路由" --> V
```

- `npm run dev`：`vite dev --port 5173 --host`；[vite.config.js](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/vite.config.js) 将 `/api` 代理到 `http://localhost:8080`（免 CORS）。
- `npm run build`：adapter-auto；`npm run preview`：4173 预览。
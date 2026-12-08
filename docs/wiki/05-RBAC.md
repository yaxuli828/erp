# 05 · 权限模型（RBAC）

## 1. 模型组成

```
user ──< user_roles >── role ──< role_permissions(state: allow|deny) >── permission
```

- 一个用户可有多个角色；一个权限点在每个角色上最多一条记录，状态仅 `allow` 或 `deny`。
- **三态语义**：`allow`=有权、`deny`=禁止、`none`=无权（`role_permissions` 无记录）。
- 权限点三种类型：`menu`（页面可见性，parent_code 组树）、`button`（控件显隐 + 后端接口校验）、`data`（数据范围 / 表格列可见性）。

## 2. 权限判定流程（后端每次请求）

```mermaid
flowchart TB
    REQ["请求进入 handler"] --> TOK{"Bearer token<br/>解码有效？"}
    TOK -- 否 --> E401["401 Unauthorized"]
    TOK -- 是 --> TV{"token.tv ==<br/>users.token_version？"}
    TV -- 否 --> E401
    TV -- 是 --> ADMIN{"用户绑定<br/>code='admin' 角色？"}
    ADMIN -- 是 --> OK["放行（admin 全权限）"]
    ADMIN -- 否 --> LOAD["load_user_perms 实时查库<br/>user_roles × role_permissions × permissions"]
    LOAD --> MERGE["多角色合并"]
    MERGE --> D{"任一角色 deny？"}
    D -- 是 --> NO["无权"]
    D -- 否 --> A{"任一角色 allow？"}
    A -- 是 --> OK
    A -- 否 --> NO
    NO --> E403["403 Forbidden<br/>{error: '缺少权限：<code>'}"]
```

文字版规则（[rbac.rs · load_user_perms](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/src/routes/rbac.rs#L23-L54)）：

> **任一角色 deny → 无权；否则任一角色 allow → 有权；否则无权。**

- `admin` 角色（用户绑定 code='admin' 的角色）→ `is_admin=true`，**拥有全部权限且不可配置**（`set_role_perms` 直接 403）。
- `users.role` legacy 列只用于展示与 JWT，不做权限判定；判定完全走角色表。
- **登录态撤销**：JWT 载荷携带 `tv`；`require_perm` 与 `/api/auth/me`（以及 `/api/units/convert`）先经 `check_token_version` 比对 `users.token_version`，不一致（如管理员重置过密码）即 401，需重新登录。修改密码时 `token_version + 1`。
- **登录限速**：同一用户名 15 分钟内登录失败 ≥10 次 → 429（内存计数，登录成功即清零；Rust 与 Node 后端各自独立计数）。

## 4. 判定时机

| 层 | 位置 | 机制 |
|---|---|---|
| 登录/会话 | `POST /api/auth/login`、`GET /api/auth/me` | 响应携带合并后的 `permissions[]` + `is_admin`，前端存入 `session` |
| 前端菜单 | `(app)/+layout.svelte` | `session.can('menu:xxx')` 控制导航显隐 |
| 前端按钮/列 | 各页面 + DataTable | 按钮 `session.can('btn:...')` 显隐；表格列 `perm` 字段过滤（`data:*:col:*`） |
| 后端接口 | 各写 handler 首行 | `require_perm(&auth, &state.db, code)` → 无权限 403 `{"error":"缺少权限：<code>"}` |
| 数据范围 | `units::list`、`batch_templates::list` | `units_scope()` / batch_templates 同口径：`data:<page>:all`→全部；`data:<page>:own`→`created_by=本人`；都无→空列表 |

注意后端权限**每次请求实时查库**，权限配置保存后立即生效（无需重新登录，但前端已缓存的 perms 需刷新页面/重新登录才会更新）。

## 5. 权限配置流程（角色管理页）

```mermaid
sequenceDiagram
    autonumber
    participant R as 角色管理页<br/>roles/+page.svelte
    participant PC as PermConfig 组件
    participant BE as 后端 rbac 模块
    participant DB as MySQL

    R->>BE: GET /api/permissions（菜单树数据源）
    BE-->>R: 全量权限目录
    R->>BE: GET /api/roles/{id}/permissions
    BE->>DB: permissions LEFT JOIN role_permissions
    BE-->>R: {code: allow/deny/none} 三态映射
    R->>PC: 渲染菜单树 + 三态单选（states $bindable）
    Note over R,PC: 管理员勾选 有权/无权/禁止
    R->>BE: PUT /api/roles/{id}/permissions {states}
    BE->>BE: admin 角色 → 403；校验编码与状态值
    BE->>DB: 事务：DELETE 全量 → INSERT allow/deny（none 不写库）
    BE-->>R: 200 states 回显
```

1. `GET /api/permissions` 拉全量目录 → [PermConfig](file:///Users/liyaxu/Documents/trae_projects/ERP/frontend/src/lib/PermConfig.svelte) 按菜单树渲染。
2. `GET /api/roles/{id}/permissions` 拉三态映射（LEFT JOIN 补 `none`）。
3. 用户点选后 `PUT /api/roles/{id}/permissions`，body `{states: {code: allow|deny|none}}`，后端校验编码与状态值后**事务内整体替换**（none 不写库）。

## 6. 新增功能的权限接入清单（项目约定）

| 新增内容 | 权限点 | 动作 |
|---|---|---|
| 一级/二级菜单 | `menu:<page>`（parent_code 指上级） | 迁移 `INSERT IGNORE`；导航 `session.can` 门控 |
| 页面控件 | `btn:<page>:<action>` | 迁移插入；前端按钮显隐；后端写接口 `require_perm` |
| 数据范围 | `data:<page>:all` / `data:<page>:own` | 迁移插入；列表接口按范围过滤 |
| 表格列 | `data:<page>:col:<field>` | 迁移插入；前端列定义加 `perm` |
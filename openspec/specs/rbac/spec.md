# rbac 权限模型

## Purpose

三态 RBAC 权限模型：权限点目录、角色 CRUD、角色权限配置（有权 allow / 无权 none / 禁止 deny）、多角色合并与前后端门控。对应后端 `backend/src/routes/rbac.rs`，前端 `lib/session.svelte.js`、`lib/PermConfig.svelte`、roles 页。

## Requirements

### Requirement: 权限点目录
系统 SHALL 维护权限点目录表 `permissions`（code 唯一，type ∈ menu/button/data），并提供 `GET /api/permissions`（门控 `menu:permission:roles`）按 sort_order 返回全量。

#### Scenario: 权限点命名约定
- **WHEN** 注册新权限点
- **THEN** 遵循 `menu:<page>`（菜单+列表接口门控）、`btn:<page>:<action>`（写操作门控）、`data:<page>:all|own|col:<field>`（数据范围/列可见性）格式

### Requirement: 角色 CRUD
系统 SHALL 提供角色的增删改查接口；`is_system=1` 的内置角色（admin）不可修改/删除（403）；被 `user_roles` 引用的角色不可删除（400）；删除角色时先清 `role_permissions`。

#### Scenario: 删除被引用角色
- **WHEN** 删除仍有用户绑定的角色
- **THEN** 返回 400；解除绑定后方可删除

### Requirement: 三态权限配置
系统 SHALL 以 `role_permissions.state`（allow/deny）+ 无记录（none）表达三态；`GET /api/roles/{id}/permissions` 返回全量 `{code: allow/deny/none}` 映射；PUT 时事务内全删全插，none 不落库。admin 角色拒绝配置（403「拥有全部权限」）。

#### Scenario: 保存三态
- **WHEN** 提交 `{states: {code: allow|deny|none}}`
- **THEN** allow/deny 落库，none 删除记录；非法 code 或状态返回 400

### Requirement: 多角色合并规则
系统 SHALL 按「deny 优先」合并用户多角色权限：任一角色 deny → 无权；否则任一 allow → 有权；无记录 → none。

#### Scenario: deny 覆盖 allow
- **WHEN** 用户对同一权限点在角色 A 为 allow、角色 B 为 deny
- **THEN** 合并结果为无权（403）

### Requirement: admin 直通
admin 角色用户 SHALL `is_admin=true`，绕过一切权限检查直通（前端 `can(code) = is_admin || perms.includes(code)`，后端 `require_perm` 同口径）。

#### Scenario: admin 访问
- **WHEN** admin 用户访问任意受门控接口
- **THEN** 直接放行，不查权限记录

### Requirement: 路由级前端守卫
前端 SHALL 以 `ROUTE_PERMS` 表（路径→menu 编码）做路由守卫：无权时跳转首个有权路由；全部无权时显示 denied 提示（防死循环）。

#### Scenario: 无权直达 URL
- **WHEN** 用户手动输入无权限页面路径
- **THEN** 自动跳转其有权限的首个路由，不出现空白或死循环
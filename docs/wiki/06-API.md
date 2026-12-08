# 06 · API 参考

Base URL：`http://localhost:8080`（前端 dev 经 Vite 代理 `/api`）。
除标注外均需请求头 `Authorization: Bearer <token>`；未登录 401，权限不足 403。
错误响应统一为 `{"error": "<消息>"}`。时间字段均为 `YYYY-MM-DDTHH:mm:ss` 字符串。

**列表分页约定**：`/api/units`、`/api/categories`、`/api/products`、`/api/users` 支持可选参数 `page`、`page_size`（上限 500）。不传 `page_size` 时返回全量数组（旧行为，前端当前用法）；传了则返回 `{items, total, page, page_size}`。

**登录态撤销**：JWT 载荷含 `tv`（登录态版本）。修改密码会使该用户 `token_version+1`，所有旧令牌在下一次经 `require_perm` 校验、`/api/auth/me` 或 `/api/units/convert` 时返回 401，需重新登录。

**登录限速**：同一用户名 15 分钟内登录失败 ≥10 次，`/api/auth/login` 返回 429 `{"error":"登录失败次数过多，请 15 分钟后再试"}`。

**审计**：改密码、删除用户、用户导入会写入 `audit_logs` 表（操作人/动作/对象/详情）。

## 健康检查

| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/health` | 无 | 200 `{status:"ok",database:"up"}`；数据库不可达 503 `{status:"degraded",database:"down"}` |

## 认证 `/api/auth`

| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/auth/bootstrap` | 无 | `{needs_init: bool}`——库中无用户时为 true |
| POST | `/api/auth/register` | 仅初始 | `{username, password(≥6), display_name?}`；已有用户 403；成功返回 token + UserInfo，首用户为 admin |
| POST | `/api/auth/login` | 无 | `{username, password}` → `{token, user: UserInfo}`；凭据错误 401；失败过多 429（限速） |
| GET | `/api/auth/me` | Bearer | 当前用户 UserInfo（含 roles/permissions/is_admin） |

`UserInfo = {id, username, display_name, role, roles[], permissions[], is_admin}`。

## 用户 `/api/users`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/users` | `menu:permission:users` | 用户列表（含角色编码、建立/修改人与时间）；支持可选分页 |
| POST | `/api/users` | `btn:permission:create` | `{username, password, display_name?, role_ids[]}`；用户名为空或密码 <6 位 400；用户名重复 400 |
| PUT | `/api/users/{id}` | `btn:permission:update` | 可选字段 `display_name / password / role_ids`；密码 <6 位 400；role_ids 中角色不存在 400；不能取消自己的 admin 角色，且系统至少保留一名管理员；全部变更同一事务 |
| DELETE | `/api/users/{id}` | `btn:permission:delete` | 不能删自己；成功 204 |
| POST | `/api/users/import` | `btn:permission:import` | `{items:[{username, password, display_name?, role?}]}` → `{total, created, failed:[{row, cols, reason}]}`（前端已解析 Excel） |

## 角色与权限 `/api`（rbac 模块）

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/permissions` | `menu:permission:roles` | 权限目录 `[{id, code, type, name, parent_code, sort_order}]` |
| GET | `/api/roles` | `menu:permission:roles` | 角色列表 |
| POST | `/api/roles` | `btn:permission:create` | `{code, name, remark?}`；code 重复 400 |
| PUT | `/api/roles/{id}` | `btn:permission:update` | 系统角色（is_system）403 |
| DELETE | `/api/roles/{id}` | `btn:permission:delete` | 系统角色 403；已分配用户 400 |
| GET | `/api/roles/{id}/permissions` | `menu:permission:roles` | `{code: "allow"/"deny"/"none"}` 全量三态映射 |
| PUT | `/api/roles/{id}/permissions` | `btn:permission:update` | `{states: {code: allow/deny/none}}` 整体替换；admin 角色 403；未知编码/非法状态 400 |

## 单位 `/api/units`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/units?type=` | `menu:units`（数据范围另控） | 受 `data:units:all/own` 控制：全部 / 仅本人 / 空；支持可选分页 |
| POST | `/api/units` | `btn:units:create` | `{name, alias?}`；只能建计数单位；重名 400 |
| PUT | `/api/units/{id}` | `btn:units:update` | 系统单位 403 |
| DELETE | `/api/units/{id}` | `btn:units:delete` | 系统单位 403；被商品引用 400 |
| POST | `/api/units/import` | `btn:units:import` | `{items:[{name, alias?}]}` → `{total, created, failed}` |
| GET | `/api/units/convert?from=&to=&qty=` | Bearer（含撤销校验） | 计重单位换算 `{from, to, qty, result}`（qty 缺省 1，6 位小数）；单位不存在 404；非计重 400；已撤销令牌 401 |

## 分类 `/api/categories`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/categories` | `menu:categories` | 列表（含 parent_name），默认全量供前端组树；支持可选分页 |
| POST | `/api/categories` | `btn:categories:create` | `{name, parent_id?}`；level 由父级推导，最多三级；同级重名 400 |
| PUT | `/api/categories/{id}` | `btn:categories:update` | 改名（可移动 parent_id 校验同级重名） |
| DELETE | `/api/categories/{id}` | `btn:categories:delete` | 有子分类 400；被商品引用 400 |
| POST | `/api/categories/import` | `btn:categories:import` | `{items:[{name, parent?}]}`；parent 按名称解析，不唯一/不存在/超三级 → 行级失败 |

## 商品 `/api/products`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/products?category_id=&q=` | `menu:maintenance` | 列表；q 模糊匹配 名称/规格/条码；支持可选分页 |
| POST | `/api/products` | `btn:maintenance:create_weight` 或 `create_count`（按 product_type） | `{name, category_id, product_type, unit, spec?, barcode?, barcodes?[]}`；同分类重名/单位类型不匹配/条码重复 400；自动编码 SP+10 位（序号表原子取号） |
| GET | `/api/products/{id}` | `menu:maintenance` | 商品 + 全部条码 `barcodes[]`（主条码在前） |
| PUT | `/api/products/{id}` | `btn:maintenance:update` | 类型不可改；条码全删重插 |
| DELETE | `/api/products/{id}` | `btn:maintenance:delete` | 级联删条码，204 |

## 状态码约定

| 码 | 场景 |
|---|---|
| 400 | 业务校验失败（重名、密码过短、单位不匹配…） |
| 401 | token 缺失/过期/无效，或凭据错误 |
| 403 | 权限点缺失、系统内置资源保护、重复初始化 |
| 404 | 资源不存在 |
| 500 | 数据库错误（详情不返回，仅日志） |
| 204 | 删除成功 |
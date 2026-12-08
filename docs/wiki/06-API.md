# 06 · API 参考

Base URL：`http://localhost:8080`（前端 dev 经 Vite 代理 `/api`）。
除标注外均需请求头 `Authorization: Bearer <token>`；未登录 401，权限不足 403。
错误响应统一为 `{"error": "<消息>"}`。时间字段均为 `YYYY-MM-DDTHH:mm:ss` 字符串。

**列表分页约定**：`/api/units`、`/api/categories`、`/api/products`、`/api/users`、`/api/batch-templates` 支持可选参数 `page`、`page_size`（上限 500）。不传 `page_size` 时返回全量数组（旧行为，前端当前用法）；传了则返回 `{items, total, page, page_size}`。

**登录态撤销**：JWT 载荷含 `tv`（登录态版本）。修改密码会使该用户 `token_version+1`，所有旧令牌在下一次经 `require_perm` 校验、`/api/auth/me` 或 `/api/units/convert` 时返回 401，需重新登录。

**登录限速**：同一用户名 15 分钟内登录失败 ≥10 次，`/api/auth/login` 返回 429 `{"error":"登录失败次数过多，请 15 分钟后再试"}`。

**审计**：改密码、删除用户、用户导入会写入 `audit_logs` 表（操作人/动作/对象/详情）。

## 健康检查

| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/health` | 无 | 200 `{status:"ok",database:"up"}`；数据库不可达 503 `{status:"degraded",database:"down"}`（**双端均实际探库** `SELECT 1`，错误细节只写日志） |

## 认证 `/api/auth`

| 方法 | 路径 | 鉴权 | 说明 |
|---|---|---|---|
| GET | `/api/auth/bootstrap` | 无 | `{needs_init: bool}`——库中无用户时为 true |
| POST | `/api/auth/register` | 仅初始 | `{username, password, display_name?}`；已有用户 403；成功返回 token + UserInfo，首用户为 admin。**校验与 users 同口径**：用户名非空且 ≤64、密码 trim 后 ≥6 且原始串 ≤72（字节口径，与 `check_password_len` 一致——不 trim 会形成"可注册但同密码维护被拒"分叉）、显示名 ≤64，违规 400（Node 端同步实现）。password 必须为字符串：非字符串（数字/对象等）Node 与 Rust 均按 4xx 拒绝，不得触发 5xx。UserInfo 与 login/me 同口径按库推导 roles/permissions/is_admin（查库失败降级返回空权限 + 日志告警，不 500）；Node 端 INSERT users + 绑定角色 + 回包在同一事务（失败整体回滚） |
| POST | `/api/auth/login` | 无 | `{username, password}` → `{token, user: UserInfo}`；凭据错误 401；失败过多 429（限速） |
| GET | `/api/auth/me` | Bearer | 当前用户 UserInfo（含 roles/permissions/is_admin） |

`UserInfo = {id, username, display_name, role, roles[], permissions[], is_admin}`。

## 用户 `/api/users`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/users` | `menu:permission:users` | 用户列表（含角色编码、建立/修改人与时间）；支持可选分页 |
| POST | `/api/users` | `btn:permission:create` | `{username, password, display_name?, role_ids[]}`；用户名 ≤64、密码 trim 后 6–72 位、显示名 ≤64，违规 400；用户名重复 400；持管理员变更锁写入 |
| PUT | `/api/users/{id}` | `btn:permission:update` | 可选字段 `display_name / password / role_ids`；**`null` 视为缺省不变更该字段**（对齐 Rust serde `Option`；Node 曾把 `null` 当显式传值致 `display_name:null` 静默写成 "null"，已归一为缺省）；密码 6–72、显示名 ≤64（trim 后判定，落库同为 trim 值），违规 400；role_ids 中角色不存在 400；不能取消自己的 admin 角色，且系统至少保留一名管理员（改角色时持管理员变更锁）；全部变更同一事务 |
| DELETE | `/api/users/{id}` | `btn:permission:delete` | 不能删自己；删管理员时要求系统仍余其他管理员（**无条件持管理员变更锁**，判定与删除同锁保护）；并发下已被他人删除 404；成功 204 |
| POST | `/api/users/import` | `btn:permission:import` | `{items:[...]}`（items 必填数组）→ `{total, created, failed:[{row, cols, reason}]}`；用户名 ≤64、密码 6–72；含 admin 行时持管理员变更锁；并发唯一键/角色缺失按行失败（前端已解析 Excel） |

## 角色与权限 `/api`（rbac 模块）

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/permissions` | `menu:permission:roles` | 权限目录 `[{id, code, type, name, parent_code, sort_order}]` |
| GET | `/api/roles` | `menu:permission:roles` | 角色列表 |
| POST | `/api/roles` | `btn:permission:create` | `{code, name, remark?}`；code 重复 400；code ≤64、name ≤64、remark ≤255 违规 400 |
| PUT | `/api/roles/{id}` | `btn:permission:update` | 系统角色（is_system）403；name ≤64、remark ≤255 违规 400 |
| DELETE | `/api/roles/{id}` | `btn:permission:delete` | 系统角色 403；已分配用户 400 |
| GET | `/api/roles/{id}/permissions` | `menu:permission:roles` | `{code: "allow"/"deny"/"none"}` 全量三态映射 |
| PUT | `/api/roles/{id}/permissions` | `btn:permission:update` | `{states: {code: allow/deny/none}}` 整体替换；admin 角色 403；未知编码/非法状态 400；**states 必填**（缺失/非对象 400，防止误清空全部权限） |

## 单位 `/api/units`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/units?type=` | `menu:units`（数据范围另控） | 受 `data:units:all/own` 控制：全部 / 仅本人 / 空；`?type=` 筛选**先 trim 再判空**（纯空格视为不过滤、去首尾空格，双端一致，对齐 products `q` 口径）；支持可选分页；时间字段统一 ISO 'T' 分隔格式（双端一致） |
| POST | `/api/units` | `btn:units:create` | `{name, alias?}`；只能建计数单位；重名 400；名称（trim 后）≤64 **字符**、别名（trim 后）≤255 **字符** 违规 400，落库同为 trim 值（VARCHAR 按字符计：Rust `chars().count()`、Node `[...s].length` 码点） |
| PUT | `/api/units/{id}` | `btn:units:update` | 系统单位 403；名称 ≤64、别名 ≤255 违规 400；**被商品引用的在用单位禁止改名**（400）；查重/占用检查/改名同事务带行锁，**占用检查与 source 判定用锁内重读的实时 name/source**（防事务外过期快照被并发改名绕过） |
| DELETE | `/api/units/{id}` | `btn:units:delete` | 系统单位 403；被商品引用 400；同事务带行锁（name/source 同样锁内重读） |
| POST | `/api/units/import` | `btn:units:import` | `{items:[{name, alias?}]}`（items 必填数组）→ `{total, created, failed}` |
| GET | `/api/units/convert?from=&to=&qty=` | Bearer（含撤销校验） | 计重单位换算 `{from, to, qty, result}`（qty 缺省 1，6 位小数）；**from/to 缺失 400**；单位不存在 404；非计重 400；已撤销令牌 401 |

## 分类 `/api/categories`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/categories` | `menu:categories` | 列表（含 parent_name），默认全量供前端组树；支持可选分页 |
| POST | `/api/categories` | `btn:categories:create` | `{name, parent_id?}`；name ≤64 **字符**（超长 400；VARCHAR 按字符计：Rust `chars().count()`、Node `[...s].length` 码点）；level 由父级推导，最多三级；同级重名 400；上级推导/查重/插入同一事务且上级行 `FOR UPDATE`（Node 端同样实现）；**返回完整 Category**（含 parent_name/审计字段/时间） |
| PUT | `/api/categories/{id}` | `btn:categories:update` | 改名（name ≤64 字符超长 400；按库中真实 parent_id 校验同级重名）；不存在/并发删除 404（Node 端同样实现 affectedRows=0→404 + 回查兜底）；返回完整 Category |
| DELETE | `/api/categories/{id}` | `btn:categories:delete` | 有子分类 400；被商品引用 400；不存在 404；锁自身行 `FOR UPDATE` 后检查再删（Node 端同样实现） |
| POST | `/api/categories/import` | `btn:categories:import` | `{items:[{name, parent?}]}`（items 必填数组）；parent 按名称解析（**两端均按小写归一**，对齐 ci 排序规则），不唯一/不存在/超三级/name >64 字符 → 行级失败；**各失败分支（上级不存在/快照查重/唯一键兜底）都释放文件内去重占位 seen**（Rust/Node 双端一致，第 19-28 轮家族）；文件内去重与快照查重同样小写归一；插入前上级行 `FOR UPDATE`（Node 端同样实现） |

## 商品 `/api/products`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/products?category_id=&q=` | `menu:maintenance` | 列表；q 模糊匹配 名称/规格/条码；支持可选分页；**category_id 过滤含后代**（点一级/二级分类列出其下所有层级挂载的商品，三级精确匹配；分类最多三级，SQL 递归两层实现，Node 端一致）；行内含 `brand`/`multi_unit`/`units_count` |
| POST | `/api/products` | `btn:maintenance:create_weight` 或 `create_count`（按 product_type） | `{name, category_id, product_type, unit, spec?, brand?, barcode?, barcodes?[], multi_unit?, units?[]}`；同分类重名/单位类型不匹配/条码重复 400；**分类必须为三级分类**（非三级 400「商品只能挂在三级分类下」，不存在 404）；自动编码 SP+10 位（序号表原子取号）；分类/单位存在性检查在事务内 `FOR UPDATE`（Node 端同样实现）；**多单位**：`multi_unit=true` 时 `units[]`（`{to_unit, qty?}` 计重首级为 `{to_unit, gross_weight, tare_weight}`）按链校验——首级源=基本单位、后续级源=上一级目标、单位不重复、计重商品首级 计重→计数（`tare_weight` 可缺省=0，净重=毛重-皮重 自动算）其余级 计数→计数（qty>0），**计重→计重 400**（units 内置 base_rate 已覆盖）；开启但空链 400 |
| GET | `/api/products/{id}` | `menu:maintenance` | 商品 + 全部条码 `barcodes[]`（主条码在前）+ 多单位转换链 `units[]`（`sort_order/from_unit/to_unit/qty/gross_weight/tare_weight/net_weight`，按级序） |
| PUT | `/api/products/{id}` | `btn:maintenance:update` | 请求体同 POST（**`product_type` 必填**，但更新时不改写该列）；类型不可改；**分类必须为三级分类**（同 POST 校验）；条码全删重插；**多单位转换链全删重插**（`multi_unit=false` 或空 `units` 时只清不写）；事务内锁序 分类→单位→商品自身行（Node 端同样实现），并发删除时 `affectedRows=0` → 404 |
| DELETE | `/api/products/{id}` | `btn:maintenance:delete` | 级联删条码与多单位转换链（FK CASCADE），204 |

## 批次模版 `/api/batch-templates`

| 方法 | 路径 | 所需权限 | 说明 |
|---|---|---|---|
| GET | `/api/batch-templates?q=` | `menu:batch_template` | 列表；q 对名称模糊（先 trim 再判空）；受 `data:batch_template:all/own` 数据范围控制（都无→空列表）；行内含 `attr_count`/`bound_count`；支持可选分页 |
| POST | `/api/batch-templates` | `btn:batch_template:create` | `{name, remark?, attrs:[{name, attr_type, is_required?, default_value?, options?[]}]}`；模版名 ≤64、属性名 ≤64、候选值 ≤64、默认值 ≤255、备注 ≤255（均 trim 后按**字符**计，违规 400）；重名 400；`attr_type` ∈ text/textarea/enum/image/video；属性名/候选值同模版（属性）内 ci 去重 400；enum 至少 1 候选值；image/video 传默认值 400、enum 默认值须命中候选值；返回 `{id}` |
| GET | `/api/batch-templates/{id}` | `menu:batch_template` | 详情：基本信息 + `attrs[]`（含 `options[]`，按 sort_order）+ `bound_products[]`（product_id/name/code）；不存在 404 |
| PUT | `/api/batch-templates/{id}` | `btn:batch_template:update` | 请求体同 POST；**属性全量替换**（删除级联候选值后按入参顺序重写，sort_order=下标）；事务内锁模版自身行；改名查重/1062 兜底 400；不存在 404 |
| DELETE | `/api/batch-templates/{id}` | `btn:batch_template:delete` | **删除保护**：已绑定商品 → 400「该模版已绑定 N 个商品，请先解除绑定」；否则 204（属性/候选值 CASCADE） |
| GET | `/api/batch-templates/{id}/products` | `menu:batch_template` | 绑定弹窗候选商品：q 对名称/编码/规格模糊 + 可选分页；每行含 `bound_template_id`（NULL=未绑定，非本模版 id=他绑） |
| PUT | `/api/batch-templates/{id}/products` | `btn:batch_template:bind` | `{product_ids[]}` 全量设置绑定；商品不存在 400 列出缺失 id；已被其他模版占用 400 指明商品名；并发窗口 `product_id UNIQUE` 兜底 400「商品 X 已绑定其他模版」；返回 `{id, bound}` |

## 状态码约定

| 码 | 场景 |
|---|---|
| 400 | 业务校验失败（重名、密码过短、单位不匹配…） |
| 401 | token 缺失/过期/无效，或凭据错误 |
| 403 | 权限点缺失、系统内置资源保护、重复初始化 |
| 404 | 资源不存在 |
| 500 | 数据库错误（详情不返回，仅日志） |
| 204 | 删除成功 |
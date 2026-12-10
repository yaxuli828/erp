# user-management 用户管理

## Purpose

用户 CRUD、角色分配、密码重置（联动登录态撤销）、Excel 批量导入与审计日志。对应后端 `backend/src/routes/users.rs`，前端 `routes/(app)/users` 页。

## Requirements

### Requirement: 用户列表
系统 SHALL 提供 `GET /api/users`（门控 `menu:permission:users`）：支持可选分页（传 page/page_size 返回 `{items,total,page,page_size}`，不传返回全量数组）。

#### Scenario: 分页与全量
- **WHEN** 不传分页参数
- **THEN** 返回全量数组（旧行为兼容）；传参时返回分页对象

### Requirement: 创建用户
系统 SHALL 提供 `POST /api/users`（门控 `btn:permission:create`）：用户名/显示名/密码校验同注册口径；角色去重并校验存在性；含 admin 角色时 legacy `role` 列写 'admin'，否则 'operator'。

#### Scenario: 用户名冲突
- **WHEN** 用户名已存在（唯一键 1062）
- **THEN** 返回 400「已存在」

### Requirement: 密码口径统一
系统 SHALL 在注册/创建用户/修改密码/用户导入四处以同一口径校验密码：按**原始串**字符数（Unicode 码点）判 6–72，不 trim；校验与 bcrypt 哈希均用原始串，杜绝"校验 trim、哈希原始串"导致的同密码登录行为分叉。

#### Scenario: 尾随空格密码
- **WHEN** 以密码 `"secret "`（含尾随空格，7 字符）创建用户
- **THEN** 创建成功，且用 `"secret "` 可登录、用 `"secret"` 登录 401

### Requirement: 更新用户与零管理员保护
系统 SHALL 提供 `PUT /api/users/{id}`（门控 `btn:permission:update`）：可改显示名/密码/角色；取消 admin 角色时不能是自己（400），且系统必须保留至少一名 admin（400）；改密码触发 `token_version+1` 并写审计 `user.password`。

#### Scenario: 删除/降级最后管理员
- **WHEN** 操作将导致系统中无 admin
- **THEN** 返回 400 拒绝

### Requirement: 删除用户
系统 SHALL 提供 `DELETE /api/users/{id}`（门控 `btn:permission:delete`）：不能删自己（400）、不能删最后一名 admin（400）；成功返回 204 并写审计 `user.delete`。

#### Scenario: 级联清理
- **WHEN** 用户被删除
- **THEN** `user_roles` 经外键 CASCADE 自动清理

### Requirement: 管理员操作互斥
系统 SHALL 在用户增删改期间持有 `GET_LOCK('erp_admin_change',5)` 全局锁，防并发下管理员数量竞态。

#### Scenario: 并发管理员变更
- **WHEN** 两个管理员变更请求并发
- **THEN** 串行执行，锁获取超时返回 500「系统繁忙」

### Requirement: Excel 批量导入
系统 SHALL 提供 `POST /api/users/import`（门控 `btn:permission:import`，请求体 ≤10MB）：整体事务、逐行校验（用户名非空 ≤64、显示名 ≤64、密码 6–72、大小写不敏感去重、角色存在）；失败行记入 `failed[{row,cols,reason}]`（密码打码）；死锁（1213/1205）整单回滚并提示可重试；返回 `{total,created,failed[]}` 并写审计 `user.import`。

#### Scenario: 部分行失败
- **WHEN** 部分行校验失败
- **THEN** 其余行正常入库，failed 明细返回给前端供「下载失败数据」

### Requirement: 审计日志
系统 SHALL 将改密码/删除用户/用户导入写入 `audit_logs`（actor/action/target/detail/created_at）；审计写入失败仅告警，不影响主流程。

#### Scenario: action 取值
- **WHEN** 发生用户敏感操作
- **THEN** action 记录为 `user.password` / `user.delete` / `user.import`
# user-auth 用户认证

## Purpose

提供系统登录认证能力：JWT 签发与校验、首个管理员初始化（bootstrap）、登录态撤销（token_version）与登录限速。对应后端 `backend/src/routes/auth.rs`、`backend/src/auth.rs`，前端 `routes/login`、`lib/api.js`、`lib/session.svelte.js`。

## Requirements

### Requirement: 账密登录
系统 SHALL 提供 `POST /api/auth/login`：校验用户名密码（bcrypt），成功后返回 JWT 与用户信息（id/username/display_name/role/roles[]/permissions[]/is_admin）。

#### Scenario: 登录成功
- **WHEN** 提交正确的用户名与密码
- **THEN** 返回 200 与 `{token, user}`，user 含权限编码数组

#### Scenario: 凭据错误
- **WHEN** 用户不存在或密码错误
- **THEN** 统一返回 401「用户名或密码错误」（不区分具体原因，防用户名枚举）

### Requirement: JWT 规格
系统 SHALL 使用 HS256 签发 JWT：密钥取环境变量 `JWT_SECRET`（缺省 `dev-secret-change-me` 并告警），有效期 24h，Claims 含 `{sub, username, role, exp, tv}`。

#### Scenario: 令牌校验
- **WHEN** 请求携带 Bearer token 访问受保护接口
- **THEN** 校验签名与过期时间，并比对库中 `users.token_version`；tv 不一致返回 401「登录状态已失效」

### Requirement: 首个管理员初始化
系统 SHALL 提供 `GET /api/auth/bootstrap`（返回 `needs_init`）与 `POST /api/auth/register`：仅当 users 表为空时允许注册，注册者获得 admin 角色。

#### Scenario: 并发注册防护
- **WHEN** 两个请求同时尝试 bootstrap 注册
- **THEN** 通过 `GET_LOCK('erp_bootstrap_register',5)` 串行化，后到者因 COUNT>0 返回 403

#### Scenario: 注册校验
- **WHEN** 用户名非空且 ≤64 字符、密码 trim 后 ≥6 且原始 ≤72 字节
- **THEN** 通过校验并创建用户；否则 400

### Requirement: 登录限速
系统 SHALL 对同一用户名做内存限速：15 分钟窗口内失败 ≥10 次返回 429；登录成功清除计数。

#### Scenario: 用户名归一化防绕过
- **WHEN** 攻击者用 Unicode 组合记号/零宽字符变形用户名
- **THEN** 计数 key 经 NFD 分解剔除 Mn/Cf/Cc 与零宽字符、trim+lowercase 后归一，与 MySQL ci 排序规则同口径

### Requirement: 登录态撤销
管理员修改用户密码时 SHALL 将 `users.token_version +1`，使该用户所有旧 token 立即失效。

#### Scenario: 旧令牌失效
- **WHEN** 用户 A 密码被重置后，A 持旧 token 调用任意接口
- **THEN** 返回 401，前端清除本地 token 并跳转登录页

### Requirement: 前端会话与 401 处理
前端 SHALL 将 token 存于 localStorage（`erp_token`），请求自动附加 Bearer；收到 401 时统一清 token、清会话并去抖跳转 `/login`。

#### Scenario: 会话过期
- **WHEN** 任意接口返回 401
- **THEN** 清除 `erp_token` 与 session，跳转登录页（已在登录页则不重复跳）
// ERP 预览 API 服务器（Node 实现，接口契约与 backend/ 的 Axum 后端一致）
// 数据存真实 MySQL：schema 与种子来自 backend/migrations/，可与 Rust 后端共用同一库。
// 兼容点：JWT 为 HS256 + JWT_SECRET（默认 dev-secret-change-me）；密码为 bcrypt 哈希。
//
// 环境变量：MYSQL_HOST(127.0.0.1) MYSQL_PORT(3306) MYSQL_USER(root) MYSQL_PASSWORD(root) MYSQL_DATABASE(erp) JWT_SECRET
// 跨会话/跨容器共享数据时，把 MYSQL_HOST 指向运行 MySQL 的容器地址即可。

const http = require('http');
const crypto = require('crypto');
const mysql = require('mysql2/promise');
const bcrypt = require('bcryptjs');

const PORT = +(process.env.PORT || 8080);
const JWT_SECRET = process.env.JWT_SECRET || 'dev-secret-change-me';

const pool = mysql.createPool({
	host: process.env.MYSQL_HOST || '127.0.0.1',
	port: +(process.env.MYSQL_PORT || 3306),
	user: process.env.MYSQL_USER || 'root',
	password: process.env.MYSQL_PASSWORD || 'root',
	database: process.env.MYSQL_DATABASE || 'erp',
	connectionLimit: 10,
	waitForConnections: true,
	dateStrings: true,
	// 注意：mysql2 默认 flags 已含 FOUND_ROWS（connection_config.js getDefaultFlags），
	// UPDATE 的 affectedRows 默认即返回**匹配**行数（非实际变更行数）——
	// products PUT 依赖 affectedRows=0 判"并发删除"，此默认语义正好正确。
	// 切勿配 flags: ['-FOUND_ROWS']：'-' 前缀是从默认集中剔除，会真正关掉该语义
});

// ---------- JWT（HS256，与 Rust jsonwebtoken 默认头一致） ----------
const b64url = (buf) => Buffer.from(buf).toString('base64url');

function issueToken(id, username, role, tv = 0) {
	const exp = Math.floor(Date.now() / 1000) + 24 * 3600;
	const head = b64url(JSON.stringify({ alg: 'HS256', typ: 'JWT' }));
	const body = b64url(JSON.stringify({ sub: id, username, role, exp, tv }));
	const sig = crypto.createHmac('sha256', JWT_SECRET).update(`${head}.${body}`).digest('base64url');
	return `${head}.${body}.${sig}`;
}

function decodeToken(token) {
	const parts = String(token || '').split('.');
	if (parts.length !== 3) return null;
	try {
		const sig = crypto.createHmac('sha256', JWT_SECRET).update(`${parts[0]}.${parts[1]}`).digest('base64url');
		// 常量时间比较：签名比对耗时不随前缀匹配长度变化，防时序侧信道
		if (sig.length !== parts[2].length) return null;
		if (!crypto.timingSafeEqual(Buffer.from(sig), Buffer.from(parts[2]))) return null;
		const claims = JSON.parse(Buffer.from(parts[1], 'base64url').toString());
		// 无 exp 的 token 一律拒绝（自签/伪造 token 不得永久有效；签发方恒带 exp）
		if (typeof claims.exp !== 'number' || claims.exp < Math.floor(Date.now() / 1000)) return null;
		return claims;
	} catch {
		return null;
	}
}

// ---------- 登录限速（内存版）：窗口内失败过多则暂时拒绝（与 Rust 后端一致） ----------
const LOGIN_MAX_FAILS = 10;
const LOGIN_FAIL_WINDOW_MS = 15 * 60 * 1000;
const loginFails = new Map(); // username -> { n, first }

// 限速表容量上限：防止海量不重复用户名撑大内存（与 Rust 后端一致）
const LOGIN_FAILS_MAX_ENTRIES = 10000;

// 限速 key 归一化：MySQL utf8mb4_unicode_ci 大小写不敏感、忽略尾随空格、忽略重音，
// 且**部分 Format/Control 字符权重为零**（实测 U+200B 零宽空格、U+2060 词连接符：
// 'ad\u200Bmin' 命中 'admin' 行）——key 必须同样归一：NFD 分解后剔除
// Mn（组合记号）+ Cf（Format）+ Cc（Control），再 trim+lowercase（与 Rust norm_login_key 同口径）。
// 宁可过度归一（病态用户名共享桶）不可欠归一（变体独享额度绕过爆破限速）
function normLoginKey(username) {
	return String(username ?? '').normalize('NFD').replace(/[\p{Mn}\p{Cf}\p{Cc}]/gu, '').trim().toLowerCase();
}

function loginBlocked(username) {
	const e = loginFails.get(normLoginKey(username));
	if (!e) return false;
	if (Date.now() - e.first > LOGIN_FAIL_WINDOW_MS) {
		loginFails.delete(normLoginKey(username));
		return false;
	}
	return e.n >= LOGIN_MAX_FAILS;
}

function loginRecordFail(username) {
	const key = normLoginKey(username);
	const now = Date.now();
	// 与 Rust 一致：先剔除窗口外过期条目再做容量检查——否则过期死条目占表，
	// 满 10000 时整表提前 clear，重置所有正常用户的失败计数（缩短限速窗口、弱化爆破防护）
	for (const [k, e] of loginFails) {
		if (now - e.first > LOGIN_FAIL_WINDOW_MS) loginFails.delete(k);
	}
	const e = loginFails.get(key);
	if (!e) {
		// 容量兜底：超限说明正被海量伪造用户名攻击，清空重新计数
		if (loginFails.size >= LOGIN_FAILS_MAX_ENTRIES) loginFails.clear();
		loginFails.set(key, { n: 1, first: now });
	} else {
		e.n += 1;
	}
}

function loginClear(username) {
	loginFails.delete(normLoginKey(username));
}

// ---------- HTTP 工具 ----------
class ApiError extends Error {
	constructor(status, message) {
		super(message);
		this.status = status;
	}
}

function send(res, status, body) {
	const data = body === undefined ? '' : JSON.stringify(body);
	res.writeHead(status, {
		'Content-Type': 'application/json; charset=utf-8',
		'Access-Control-Allow-Origin': '*',
		'Access-Control-Allow-Headers': 'Authorization, Content-Type',
		'Access-Control-Allow-Methods': 'GET, POST, PUT, DELETE, OPTIONS',
	});
	res.end(data);
}

// 请求体体积上限：默认 2MB，导入路由（/import）10MB；超限 413（防超大 body 打爆内存）
const BODY_MAX = 2 * 1024 * 1024;
const BODY_MAX_IMPORT = 10 * 1024 * 1024;

function readBody(req, limit = BODY_MAX) {
	return new Promise((resolve, reject) => {
		let raw = '';
		let size = 0;
		req.on('data', (c) => {
			size += c.length;
			if (size > limit) {
				reject(new ApiError(413, '请求体过大'));
				req.destroy();
				return;
			}
			raw += c;
		});
		req.on('end', () => {
			if (!raw) {
				// 空 body 保持 {}（GET/DELETE 无体依赖此路径；Rust 空体 422 残余分叉记 wiki）
				resolve({});
				return;
			}
			try {
				resolve(JSON.parse(raw));
			} catch {
				// 与 Rust axum Json 语法错误一致：损坏 JSON 422（原静默当 {} 会绕过字段校验）
				reject(new ApiError(422, '请求体 JSON 格式不正确'));
			}
		});
		req.on('error', reject);
	});
}

// LIKE 通配符转义（与 Rust routes::escape_like 同语义）：用户输入的 \ % _ 按字面匹配。
// SQL 需配 `LIKE ? ESCAPE '\\'`（MySQL 字符串字面量中 '\\' 即单个反斜杠转义符）
function escapeLike(s) {
	return String(s).replace(/\\/g, '\\\\').replace(/%/g, '\\%').replace(/_/g, '\\_');
}

// ---------- 列表分页（与 Rust 后端语义一致） ----------
const MAX_PAGE_SIZE = 500;

// 传 page_size 时返回分页；未传时返回 null（保持全量数组旧行为）
function parsePaging(url) {
	// 与 Rust 后端一致：不传 page_size 返回全量（兼容旧行为）；
	// 传了但非法 → 400，不再静默退化为全表查询
	const raw = url.searchParams.get('page_size');
	if (raw === null) return null;
	// 严格整数解析（对齐 Rust i64::parse：接受前导 +，拒绝 "10.0"/"1e3" 等）；
	// "+5" 经 URLSearchParams 已解码为 " 5"（trim 后通过），此正则覆盖 %2B5 的字面 + 情形
	if (!/^\+?\d+$/.test(raw.trim())) throw new ApiError(400, 'page_size 必须为正整数');
	const ps = Number(raw.trim());
	if (!(ps > 0)) throw new ApiError(400, 'page_size 必须为正整数');
	// page 与 Rust 一致：非法/缺省回退 1（不报错）
	const pageRaw = Number(url.searchParams.get('page') || 1);
	let page = Math.max(1, Number.isInteger(pageRaw) && pageRaw > 0 ? pageRaw : 1);
	const page_size = Math.min(ps, MAX_PAGE_SIZE);
	// 防溢出：(page-1)*page_size 不超过 JS 安全整数
	const maxPage = Math.floor(Number.MAX_SAFE_INTEGER / page_size);
	if (page > maxPage) page = maxPage;
	return { page, page_size };
}

// ---------- 权限 ----------
async function loadUserInfo(userId) {
	const [[user]] = await pool.query('SELECT id, username, display_name, role FROM users WHERE id = ?', [userId]);
	if (!user) throw new ApiError(401, '用户不存在');
	const [roleRows] = await pool.query(
		'SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?',
		[userId]
	);
	const roles = roleRows.map((r) => r.code);
	// 角色编码 ci 口径（对齐 Rust eq_ignore_ascii_case）：'Admin' 变体同样视为超管
	const is_admin = roles.some((r) => String(r).toLowerCase() === 'admin');
	const [permRows] = await pool.query(
		`SELECT p.code, rp.state FROM user_roles ur
		 JOIN role_permissions rp ON rp.role_id = ur.role_id
		 JOIN permissions p ON p.id = rp.permission_id
		 WHERE ur.user_id = ?`,
		[userId]
	);
	// 合并规则：任一角色 deny → 无权；否则任一角色 allow → 有权
	const denied = new Set();
	const allowed = new Set();
	for (const r of permRows) (r.state === 'deny' ? denied : allowed).add(r.code);
	const permissions = [...allowed].filter((c) => !denied.has(c));
	return {
		id: user.id,
		username: user.username,
		display_name: user.display_name,
		role: user.role,
		roles,
		permissions,
		is_admin,
	};
}

async function getAuth(req) {
	const header = req.headers.authorization || '';
	const token = header.startsWith('Bearer ') ? header.slice(7) : null;
	const claims = token ? decodeToken(token) : null;
	if (!claims) throw new ApiError(401, '登录已过期或令牌无效，请重新登录');
	// 防御：claim 恒为本服务签发的 'admin'/'operator'，归一后比较（ci 口径统一）
	return { id: claims.sub, username: claims.username, is_admin: String(claims.role ?? '').toLowerCase() === 'admin', tv: claims.tv ?? 0 };
}

// 登录态校验：token 的 tv 必须与 users.token_version 一致（改过密码即失效）
async function checkTokenVersion(auth) {
	const [rows] = await pool.query('SELECT token_version FROM users WHERE id = ?', [auth.id]);
	if (!rows.length) throw new ApiError(401, '用户不存在或已被删除');
	if (rows[0].token_version !== auth.tv) throw new ApiError(401, '登录状态已失效，请重新登录');
}

async function requirePerm(auth, code) {
	await checkTokenVersion(auth);
	// 与 Rust 后端一致：is_admin 以库中实时角色为准，不信 JWT claim
	// （否则管理员被降权后，旧 token 在有效期内仍拥有全部权限）
	const info = await loadUserInfo(auth.id);
	if (info.is_admin) return;
	if (!info.permissions.includes(code)) throw new ApiError(403, `缺少权限：${code}`);
}

async function userRoleCodes(userId) {
	const [rows] = await pool.query('SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?', [userId]);
	return rows.map((r) => r.code);
}

// 写入审计日志；失败只告警，不影响主流程
async function audit(actor, action, target, detail) {
	try {
		await pool.query('INSERT INTO audit_logs (actor, action, target, detail) VALUES (?, ?, ?, ?)', [actor, action, target || '', detail || '']);
	} catch (e) {
		console.warn('[audit] 写入失败:', e.message);
	}
}

// ---------- 管理员变更互斥锁（与 Rust 后端 AdminLock 一致） ----------
// MySQL 命名锁是会话级的：连接归还池时锁不会消失，必须在取锁的连接上
// 显式 RELEASE_LOCK（finally 保证）。用于串行化"系统至少保留一名管理员"
// 的检查与写入，防止并发互撤/对删导致零管理员。
async function withAdminLock(fn) {
	const conn = await pool.getConnection();
	try {
		const [[{ v }]] = await conn.query("SELECT GET_LOCK('erp_admin_change', 5) AS v");
		if (v !== 1) throw new ApiError(500, '系统繁忙，请稍后重试');
		return await fn(conn);
	} finally {
		// 释放失败必须告警：锁未释放会让后续所有管理员变更在 GET_LOCK 超时后报"系统繁忙"
		await conn.query("SELECT RELEASE_LOCK('erp_admin_change')").catch((e) => {
			console.warn('[admin-lock] 释放 erp_admin_change 失败:', e.message);
		});
		conn.release();
	}
}

// 与 Rust 后端 check_password_len 一致：按**原始串**字符数（码点）判 6–72，不 trim。
// 校验与哈希必须同口径——若校验 trim 而哈希原始串，"ab    " 类密码会出现
// "校验看似通过/拒绝但登录行为不一致"的歧义；统一按原始串计字符。
function checkPasswordLen(pw) {
	const s = String(pw ?? '');
	if ([...s].length < 6 || [...s].length > 72) throw new ApiError(400, '密码长度须在 6–72 位之间');
}

// serde String 口径：存在但非字符串 → 422（String() 强转绕过校验，与 Rust serde 反序列化失败 422 形成类别分叉）。
// 缺字段保持既有路径（必填→空→400 / 可选→''），与 Rust missing-field 422 的残余分叉记 wiki 风险清单
function expectStrReq(v, label) {
	if (v !== undefined && typeof v !== 'string') throw new ApiError(422, `${label}格式不正确`);
	return v === undefined ? '' : v;
}
function expectStrOpt(v, label) {
	if (v !== undefined && v !== null && typeof v !== 'string') throw new ApiError(422, `${label}格式不正确`);
	return v === undefined || v === null ? '' : v;
}

// 与 Rust 后端一致：字段长度上限（对应 VARCHAR 定义），超长直接 400 避免 1406→500
const USERNAME_MAX = 64;
const DISPLAY_NAME_MAX = 64;
const ALIAS_MAX = 255;

// units 回包列（与 Rust Unit 字段一致）：时间统一 DATE_FORMAT 为 ISO 'T' 分隔，
// 避免 SELECT * + dateStrings 产出 "YYYY-MM-DD HH:MM:SS" 与其他端点分叉
const UNIT_COLS = `id, name, unit_type, base_rate, source, alias, created_by, updated_by,
	 DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
	 DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at`;

// ---------- 批次属性模版（与 Rust 后端 routes/batch_templates.rs 逐字段对齐） ----------
const BT_ATTR_TYPES = ['text', 'textarea', 'enum', 'image', 'video'];

// 校验模版基本信息，返回 { name, remark }；
// 长度按码点判定（对齐 Rust chars().count()，用 [...s].length——.length 按 UTF-16 码元会对增补平面字符多计）
function validateBtTemplate(body) {
	const name = expectStrReq(body.name, '模版名称').trim();
	if (!name) throw new ApiError(400, '模版名称不能为空');
	if ([...name].length > 64) throw new ApiError(400, '模版名称最长 64 位');
	const remark = String(body.remark ?? '').trim();
	if ([...remark].length > 255) throw new ApiError(400, '备注最长 255 位');
	return { name, remark };
}

// 校验并归一化属性清单（与 Rust validate_attrs 同序同文案）：
// 名称非空/≤64/同模版内不重复（ci 口径小写归一）→ 类型合法 → 候选值（非空/≤64/不重复）→
// enum 至少 1 个候选值 → 默认值（≤255；image/video 不支持；enum 必须命中候选值）
function validateBtAttrs(rawAttrs) {
	const attrs = Array.isArray(rawAttrs) ? rawAttrs : [];
	const seen = new Set();
	const out = [];
	for (const a of attrs) {
		const item = a && typeof a === 'object' ? a : {};
		const name = String(item.name ?? '').trim();
		if (!name) throw new ApiError(400, '属性名不能为空');
		if ([...name].length > 64) throw new ApiError(400, '属性名最长 64 位');
		// 库为 utf8mb4_unicode_ci（大小写不敏感），查重按小写归一，否则撞 uq_btattr_name
		const key = name.toLowerCase();
		if (seen.has(key)) throw new ApiError(400, `属性名「${name}」重复`);
		seen.add(key);
		const attrType = String(item.attr_type ?? '');
		if (!BT_ATTR_TYPES.includes(attrType)) {
			throw new ApiError(400, `属性类型无效：${attrType}（可选 text/textarea/enum/image/video）`);
		}
		const isRequired = Boolean(item.is_required);
		const opts = [];
		const optSeen = new Set();
		for (const raw of Array.isArray(item.options) ? item.options : []) {
			const v = String(raw ?? '').trim();
			if (!v) throw new ApiError(400, '枚举候选值不能为空');
			if ([...v].length > 64) throw new ApiError(400, '枚举候选值最长 64 位');
			const okey = v.toLowerCase();
			if (optSeen.has(okey)) throw new ApiError(400, `候选值「${v}」重复`);
			optSeen.add(okey);
			opts.push(v);
		}
		if (attrType === 'enum' && !opts.length) {
			throw new ApiError(400, `枚举属性「${name}」至少需要一个候选值`);
		}
		let defaultValue = null;
		const dvRaw = item.default_value == null ? '' : String(item.default_value).trim();
		if (dvRaw) {
			if ([...dvRaw].length > 255) throw new ApiError(400, '默认值最长 255 位');
			if (attrType === 'image' || attrType === 'video') {
				throw new ApiError(400, `属性「${name}」为图片/视频类型，不支持默认值`);
			}
			if (attrType === 'enum' && !opts.some((o) => o === dvRaw)) {
				throw new ApiError(400, `属性「${name}」的默认值必须是候选值之一`);
			}
			defaultValue = dvRaw;
		}
		out.push({ name, attr_type: attrType, is_required: isRequired, default_value: defaultValue, options: opts });
	}
	return out;
}

// 写入属性与候选值（sort_order = 数组下标）；唯一键冲突兜底为 400（与 Rust insert_attrs 对齐）
async function insertBtAttrs(conn, templateId, attrs) {
	for (let i = 0; i < attrs.length; i++) {
		const a = attrs[i];
		let attrId;
		try {
			const [ins] = await conn.query(
				'INSERT INTO batch_template_attrs (template_id, name, attr_type, is_required, default_value, sort_order) VALUES (?, ?, ?, ?, ?, ?)',
				[templateId, a.name, a.attr_type, a.is_required ? 1 : 0, a.default_value, i]
			);
			attrId = ins.insertId;
		} catch (e) {
			if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `属性名「${a.name}」重复`);
			throw e;
		}
		for (let j = 0; j < a.options.length; j++) {
			try {
				await conn.query(
					'INSERT INTO batch_template_attr_options (attr_id, option_value, sort_order) VALUES (?, ?, ?)',
					[attrId, a.options[j], j]
				);
			} catch (e) {
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `候选值「${a.options[j]}」重复`);
				throw e;
			}
		}
	}
}

// ---------- 路由 ----------
async function handle(req, res, url, body) {
	const p = url.pathname;
	const m = req.method;

	// 与 Rust health.rs 一致：探库 SELECT 1，失败 503 degraded（而非恒报 up）
	if (p === '/api/health') {
		try {
			await pool.query('SELECT 1');
			return send(res, 200, { status: 'ok', database: 'up' });
		} catch (e) {
			// 与 Rust 一致：细节只写日志，不返回给客户端（避免泄漏数据库主机/账号等内部信息）
			console.error('健康检查数据库不可达:', e.message);
			return send(res, 503, { status: 'degraded', database: 'down' });
		}
	}

	// ---- 鉴权 ----
	if (p === '/api/auth/bootstrap') {
		// 与 Rust 方法约束一致：仅 GET，其余方法 405
		if (m !== 'GET') throw new ApiError(405, 'Method Not Allowed');
		const [[{ n }]] = await pool.query('SELECT COUNT(*) AS n FROM users');
		return send(res, 200, { needs_init: n === 0 });
	}
	if (p === '/api/auth/register' && m === 'POST') {
		// 与 Rust 后端一致：GET_LOCK 串行化并发注册，避免不同用户名同时读到 COUNT=0 创建多个初始管理员
		const lockConn = await pool.getConnection();
		try {
			const [[{ v }]] = await lockConn.query("SELECT GET_LOCK('erp_bootstrap_register', 5) AS v");
			if (v !== 1) throw new ApiError(500, '系统繁忙，请稍后重试');
			const [[{ n }]] = await lockConn.query('SELECT COUNT(*) AS n FROM users');
			if (n > 0) throw new ApiError(403, '系统已存在用户，无法重复初始化');
			const { username: rawUsername, password, display_name } = body;
			// 与 Rust serde 一致：username/password 为 String，非字符串拒绝 422
			// （否则 String() 强转绕过校验，与 Rust 形成错误类别分叉）
			if (typeof rawUsername !== 'string' || typeof password !== 'string') throw new ApiError(422, '请求参数格式不正确');
			const username = rawUsername.trim();
			if (!username) throw new ApiError(400, '用户名不能为空');
			// 与 Rust 后端一致：username/display_name 为 VARCHAR(64)，bcrypt 超 72 字节
			// 静默截断（不同密码同 hash）——超长/超限先 400，避免 1406→500 与弱口令
			if ([...username].length > 64) throw new ApiError(400, '用户名最长 64 位');
			// 与 Rust 后端一致：先 trim 再校验并绑定落库（校验用 trim 值、绑定原始值会形成口径分叉）
			const displayName = String(display_name ?? '').trim();
			if ([...displayName].length > 64) throw new ApiError(400, '显示名最长 64 位');
			// password 字段类型为 String，非字符串（数字/对象/数组等）
			// 被 serde 拒绝为 4xx；此处必须同样拒绝——否则 String() 强转绕过长度检查后
			// bcryptjs 类型守卫抛错 → 500，与 Rust 的 422 形成错误类别分叉
			if (typeof password !== 'string') throw new ApiError(422, '密码格式不正确');
			// 与 Rust register 同口径（checkPasswordLen）：原始串字符数 6–72，不 trim
			checkPasswordLen(password);
			const hash = await bcrypt.hash(password, 10);
			// 与 Rust 后端一致：INSERT users + 角色绑定 + 回包信息在同一事务，
			// 角色绑定失败整体回滚，避免"用户已落库但无角色绑定→孤儿管理员"
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				let r;
				try {
					[r] = await conn.query(
						"INSERT INTO users (username, password_hash, display_name, role) VALUES (?, ?, ?, 'admin')",
						[username, hash, displayName]
					);
				} catch (e) {
					if (e.code === 'ER_DUP_ENTRY') throw new ApiError(403, '系统已存在用户，无法重复初始化');
					throw e;
				}
				const [roles] = await conn.query("SELECT id FROM roles WHERE code = 'admin'");
				if (roles[0]) await conn.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [r.insertId, roles[0].id]);
				// 与 Rust 后端一致：token 在 COMMIT 前签发，签发失败回滚，避免"用户已落库但调用方 500 且无法重试注册"
				const token = issueToken(r.insertId, username, 'admin', 0);
				await conn.commit();
				// loadUserInfo 走连接池（另取连接），必须在 COMMIT 后调用——
				// 事务未提交时池内其他连接读不到未提交 INSERT，会误抛 401"用户不存在"。
				// 与 Rust 一致：注册已成功落库，回包查询失败不得把成功变成失败——降级只返回 token
				let user = null;
				try {
					user = await loadUserInfo(r.insertId);
				} catch {
					// 降级兜底（与 Rust register 同形）：注册已成功落库且首个用户必为 admin——
					// 回读失败时构造已知真实的兜底对象而非 null（token 仍可交付，/me 可补齐）
					user = { id: r.insertId, username, display_name: displayName, role: 'admin', roles: ['admin'], permissions: [], is_admin: true };
				}
				return send(res, 200, { token, user });
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
		} finally {
			await lockConn.query("SELECT RELEASE_LOCK('erp_bootstrap_register')").catch(() => {});
			lockConn.release();
		}
	}
	if (p === '/api/auth/login') {
		// 与 Rust 方法约束一致：仅 POST，其余方法 405
		if (m !== 'POST') throw new ApiError(405, 'Method Not Allowed');
		const uname = String(body.username ?? '').trim();
		// 与 Rust 后端一致：用户名/密码为空直接 400
		if (!uname || !body.password) throw new ApiError(400, '用户名和密码不能为空');
		// 与 Rust 后端一致：password 字段类型为 String，非字符串被 serde 拒绝为 422；
		// 否则 compare 类型守卫抛错 → 500，形成错误类别分叉
		if (typeof body.password !== 'string') throw new ApiError(422, '用户名和密码格式不正确');
		if (loginBlocked(uname)) throw new ApiError(429, '登录失败次数过多，请 15 分钟后再试');
		const [rows] = await pool.query('SELECT id, username, password_hash, role, token_version FROM users WHERE username = ?', [uname]);
		const user = rows[0];
		if (!user || !(await bcrypt.compare(body.password, user.password_hash))) {
			loginRecordFail(uname);
			throw new ApiError(401, '用户名或密码错误');
		}
		loginClear(uname);
		// 与 Rust 后端一致：返回 token + user 对象
		const info = await loadUserInfo(user.id);
		return send(res, 200, { token: issueToken(user.id, user.username, user.role, user.token_version), user: info });
	}
	if (p === '/api/auth/me') {
		// 与 Rust 方法约束一致：仅 GET，其余方法 405
		if (m !== 'GET') throw new ApiError(405, 'Method Not Allowed');
		const auth = await getAuth(req);
		await checkTokenVersion(auth);
		return send(res, 200, await loadUserInfo(auth.id));
	}

	// ---- 单位 ----
	if (p === '/api/units' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:units');
		// 与 Rust 后端一致：数据范围 all/own/none + ?type= 筛选（is_admin 以库中实时角色为准）
		const info = await loadUserInfo(auth.id);
		const perms = info.permissions;
		const scope = info.is_admin || perms.includes('data:units:all') ? 'all'
			: perms.includes('data:units:own') ? 'own' : 'none';
		if (scope === 'none') return send(res, 200, []);
		let sql = `SELECT ${UNIT_COLS} FROM units WHERE 1 = 1`;
		const args = [];
		const type = String(url.searchParams.get('type') || '').trim();
		if (type) {
			sql += ' AND unit_type = ?';
			args.push(type);
		}
		if (scope === 'own') {
			sql += ' AND created_by = ?';
			args.push(auth.username);
		}
		const paging = parsePaging(url);
		if (paging) {
			const [[{ n }]] = await pool.query(`SELECT COUNT(*) AS n FROM (${sql}) AS t`, args);
			const [rows] = await pool.query(`${sql} ORDER BY id LIMIT ? OFFSET ?`, [...args, paging.page_size, (paging.page - 1) * paging.page_size]);
			return send(res, 200, { items: rows, total: n, ...paging });
		}
		const [rows] = await pool.query(`${sql} ORDER BY id`, args);
		return send(res, 200, rows);
	}
	if (p === '/api/units' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:units:create');
		// 与 Rust 后端一致：仅可新增计数单位（计重单位系统内置）
		if (body.unit_type && body.unit_type !== 'count') throw new ApiError(400, '计重单位由系统内置，不可新增');
		const { name, alias } = body;
		const uname = expectStrReq(name, '名称').trim();
		if (!uname) throw new ApiError(400, '名称不能为空');
		// 与 Rust 后端一致：units.name VARCHAR(64)、alias VARCHAR(255)，超长先 400 而非 1406→500
		// 长度按码点判定（对齐 Rust chars().count()，用 [...s].length——.length 按 UTF-16 码元会对增补平面字符多计）
		if ([...uname].length > 64) throw new ApiError(400, '名称最长 64 位');
		const aliasTrimmed = String(alias ?? '').trim();
		// 与 Rust 一致：别名留空默认等于单位名称
		const finalAlias = aliasTrimmed || uname;
		if ([...finalAlias].length > ALIAS_MAX) throw new ApiError(400, `别名最长 ${ALIAS_MAX} 位`);
		const [dup] = await pool.query('SELECT id FROM units WHERE name = ?', [uname]);
		if (dup.length) throw new ApiError(400, `单位 ${uname} 已存在`);
		try {
			await pool.query(
				"INSERT INTO units (name, unit_type, source, alias, created_by, updated_by) VALUES (?, 'count', 'custom', ?, ?, ?)",
				[uname, finalAlias, auth.username, auth.username]
			);
		} catch (e) {
			// 并发下唯一键冲突兜底为 400
			if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `单位 ${uname} 已存在`);
			throw e;
		}
		const [rows] = await pool.query(`SELECT ${UNIT_COLS} FROM units WHERE name = ?`, [uname]);
		return send(res, 200, rows[0]);
	}
	if (p === '/api/units/import' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:units:import');
		// 与 Rust 后端一致：items 必填且为数组（缺失时反序列化失败 4xx，不再静默当空导入）
		if (!Array.isArray(body.items)) throw new ApiError(400, 'items 必填且必须为数组');
		const items = body.items;
		let created = 0;
		const failed = [];
		// 整体事务：任一行 SQL 出错则全部回滚，避免半截导入
		const conn = await pool.getConnection();
		try {
			await conn.beginTransaction();
			// 与 Rust 后端一致：名称必填、去重（ci 排序规则下大小写不敏感）、base_rate 置 1
			const [existing] = await conn.query('SELECT name FROM units');
			const seen = new Set(existing.map((r) => r.name.toLowerCase()));
			for (let i = 0; i < items.length; i++) {
				const it = items[i];
				const name = String(it.name ?? '').trim();
				const aliasRaw = String(it.alias ?? '').trim();
				// 与 Rust 一致：别名留空默认等于名称（落库与失败行回显同口径）
				const alias = aliasRaw || name;
				if (!name) {
					// 与 Rust 一致：失败行回显 trim 后的值
					failed.push({ row: i + 1, cols: [name, alias], reason: '名称（必填）未填写' });
					continue;
				}
				// 长度按码点判定（对齐 Rust chars().count()，用 [...s].length——.length 按 UTF-16 码元会对增补平面字符多计）
				if ([...name].length > 64) {
					failed.push({ row: i + 1, cols: [name, alias], reason: '名称最长 64 位' });
					continue;
				}
				if ([...alias].length > 255) {
					failed.push({ row: i + 1, cols: [name, alias], reason: '别名最长 255 位' });
					continue;
				}
				if (seen.has(name.toLowerCase())) {
					failed.push({ row: i + 1, cols: [name, alias], reason: '单位已存在' });
					continue;
				}
				try {
					await conn.query(
						"INSERT INTO units (name, unit_type, base_rate, source, alias, created_by, updated_by) VALUES (?, 'count', 1, 'custom', ?, ?, ?)",
						[name, alias, auth.username, auth.username]
					);
				} catch (e) {
					// 并发导入撞唯一键：按行失败而非整单回滚（与 Rust 一致）
					if (e.code === 'ER_DUP_ENTRY') {
						failed.push({ row: i + 1, cols: [name, alias], reason: '单位已存在' });
						continue;
					}
					throw e;
				}
				seen.add(name.toLowerCase());
				created++;
			}
			await conn.commit();
		} catch (e) {
			await conn.rollback();
			throw e;
		} finally {
			conn.release();
		}
		return send(res, 200, { total: items.length, created, failed });
	}
	if (p === '/api/units/convert') {
		// 与 Rust 方法约束一致：仅 GET，其余方法 405
		if (m !== 'GET') throw new ApiError(405, 'Method Not Allowed');
		// 与 Rust 后端一致：校验登录态（改过密码的旧令牌不得再调用）
		const auth = await getAuth(req);
		await checkTokenVersion(auth);
		const fromName = url.searchParams.get('from');
		const toName = url.searchParams.get('to');
		// 与 Rust 后端一致：from/to 为必填参数，缺失时 400（而非查无结果 404）
		if (fromName === null || toName === null) throw new ApiError(400, 'from 与 to 参数必填');
		const [from] = await pool.query('SELECT base_rate FROM units WHERE name = ?', [fromName]);
		const [to] = await pool.query('SELECT base_rate FROM units WHERE name = ?', [toName]);
		if (!from.length) throw new ApiError(404, `单位 ${fromName} 不存在`);
		if (!to.length) throw new ApiError(404, `单位 ${toName} 不存在`);
		if (from[0].base_rate == null || to[0].base_rate == null) throw new ApiError(400, '仅计重单位之间可以转换');
		// 与 Rust serde f64 一致：qty 缺省 1；非数字反序列化失败 422（不再 NaN→200 result=null）
		const qtyRaw = url.searchParams.get('qty');
		const qty = qtyRaw === null || qtyRaw === '' ? 1 : Number(qtyRaw);
		if (!Number.isFinite(qty)) throw new ApiError(422, 'qty 必须为数字');
		const result = Math.round(((qty * from[0].base_rate) / to[0].base_rate) * 1e6) / 1e6;
		return send(res, 200, { from: fromName, to: toName, qty, result });
	}
	let mm = p.match(/^\/api\/units\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		if (m === 'PUT') {
			// 与 Rust 一致：先校验权限再查库（403 优先于 404）
			await requirePerm(auth, 'btn:units:update');
			const [rows] = await pool.query('SELECT source, name FROM units WHERE id = ?', [id]);
			if (!rows.length) throw new ApiError(404, '单位不存在');
			// 与 Rust 后端一致：系统内置单位 403
			if (rows[0].source === 'system') throw new ApiError(403, '系统内置单位不可修改');
			const uname = expectStrReq(body.name, '名称').trim();
			if (!uname) throw new ApiError(400, '名称不能为空');
			// 与 Rust 后端一致：长度按码点判定（对齐 chars().count()）
			if ([...uname].length > 64) throw new ApiError(400, '名称最长 64 位');
			const aliasRaw = String(body.alias ?? '').trim();
			// 与 Rust 一致：别名留空默认等于名称；长度校验（码点）超长 400 而非 1406→500
			const alias = aliasRaw || uname;
			if ([...alias].length > ALIAS_MAX) throw new ApiError(400, `别名最长 ${ALIAS_MAX} 位`);
			// 与 Rust 后端一致：锁单位自身行 + 查重 + 占用检查 + 改名在同一事务，
			// 与"商品创建/编辑引用该单位"（锁单位行）串行化，防止引用悬空
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				const [locked] = await conn.query('SELECT name, source FROM units WHERE id = ? FOR UPDATE', [id]);
				if (!locked.length) throw new ApiError(404, '单位不存在');
				// 锁内重读实时 name/source（对齐 Rust）：事务外 rows[0] 是过期快照——
				// 并发改名 A→B 且商品引用 B 后，用旧名 A 查占用会落空放行，造成悬空引用
				const curName = locked[0].name;
				if (locked[0].source === 'system') throw new ApiError(403, '系统内置单位不可修改');
				const [dup] = await conn.query('SELECT id FROM units WHERE name = ? AND id <> ? LIMIT 1', [uname, id]);
				if (dup.length) throw new ApiError(400, `单位 ${uname} 已存在`);
				// 与 Rust 后端一致：商品按名称引用单位，在用单位禁止改名（避免引用悬空）。
				// 占用来源两处：products.unit 与 product_units from/to（RESTRICT 外键，漏查会 1452→500，H2）
				if (uname !== curName) {
					const [usedChain] = await conn.query('SELECT product_id FROM product_units WHERE from_unit = ? OR to_unit = ? LIMIT 1', [curName, curName]);
					if (usedChain.length) throw new ApiError(400, '单位被商品多单位链引用，请先解除相关商品的多单位配置');
					const [used] = await conn.query('SELECT id FROM products WHERE unit = ? LIMIT 1', [curName]);
					if (used.length) throw new ApiError(400, `单位「${curName}」已被商品使用，不可改名；请先调整相关商品的单位`);
				}
				await conn.query('UPDATE units SET name = ?, alias = ?, updated_by = ? WHERE id = ?', [uname, alias, auth.username, id]).catch((e) => {
					// 并发下唯一键冲突兜底为 400
					if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `单位 ${uname} 已存在`);
					throw e;
				});
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			const [u] = await pool.query(`SELECT ${UNIT_COLS} FROM units WHERE id = ?`, [id]);
			return send(res, 200, u[0]);
		}
		if (m === 'DELETE') {
			// 与 Rust 一致：先校验权限再查库（403 优先于 404）
			await requirePerm(auth, 'btn:units:delete');
			const [rows] = await pool.query('SELECT source, name FROM units WHERE id = ?', [id]);
			if (!rows.length) throw new ApiError(404, '单位不存在');
			// 与 Rust 后端一致：系统内置单位 403
			if (rows[0].source === 'system') throw new ApiError(403, '系统内置单位不可删除');
			// 与 Rust 后端一致：锁单位自身行 + 占用检查 + 删除在同一事务
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				const [locked] = await conn.query('SELECT name, source FROM units WHERE id = ? FOR UPDATE', [id]);
				if (!locked.length) throw new ApiError(404, '单位不存在');
				// 锁内重读实时 name/source（对齐 Rust）：占用检查与 system 判定不用过期快照
				if (locked[0].source === 'system') throw new ApiError(403, '系统内置单位不可删除');
				// 占用来源两处：products.unit 与 product_units from/to（RESTRICT 外键，漏查会 1452→500，H2）；
				// 占用检查只读不加锁（与 Rust 一致，避免死锁环）
				const [usedChain] = await conn.query('SELECT product_id FROM product_units WHERE from_unit = ? OR to_unit = ? LIMIT 1', [locked[0].name, locked[0].name]);
				if (usedChain.length) throw new ApiError(400, '单位被商品多单位链引用，请先解除相关商品的多单位配置');
				const [used] = await conn.query('SELECT id FROM products WHERE unit = ? LIMIT 1', [locked[0].name]);
				if (used.length) throw new ApiError(400, `单位「${locked[0].name}」已被商品使用，不可删除`);
				await conn.query('DELETE FROM units WHERE id = ?', [id]);
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			return send(res, 204);
		}
	}

	// ---- 分类 ----
	const CAT_SELECT = `SELECT c.id, c.name, c.level, c.parent_id, p.name AS parent_name,
		c.created_by, c.updated_by,
		DATE_FORMAT(c.created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
		DATE_FORMAT(c.updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
		FROM categories c LEFT JOIN categories p ON p.id = c.parent_id`;
	if (p === '/api/categories' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:categories');
		const paging = parsePaging(url);
		if (paging) {
			const [[{ n }]] = await pool.query(`SELECT COUNT(*) AS n FROM (${CAT_SELECT}) AS t`);
			const [rows] = await pool.query(`${CAT_SELECT} ORDER BY c.level, c.id LIMIT ? OFFSET ?`, [paging.page_size, (paging.page - 1) * paging.page_size]);
			return send(res, 200, { items: rows, total: n, ...paging });
		}
		const [rows] = await pool.query(`${CAT_SELECT} ORDER BY c.level, c.id`);
		return send(res, 200, rows);
	}
	if (p === '/api/categories' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:categories:create');
		const name = expectStrReq(body.name, '分类名称').trim();
		if (!name) throw new ApiError(400, '分类名称不能为空');
		// 与 Rust 后端一致：name 为 VARCHAR(64)（字符口径，chars().count()），超长直接 400 避免 1406→500
		if ([...name].length > 64) throw new ApiError(400, '分类名称最长 64 位');
		// 与 Rust 后端一致：上级推导、查重与插入在同一事务内，且上级行 FOR UPDATE——
		// 与"删除上级分类"串行化，防止检查通过后上级被并发删除产生悬空 parent_id
		const conn = await pool.getConnection();
		let r;
		try {
			await conn.beginTransaction();
			let parent = null;
			if (body.parent_id) {
				const [prows] = await conn.query('SELECT id, level FROM categories WHERE id = ? FOR UPDATE', [body.parent_id]);
				// 与 Rust 后端一致：上级不存在返回 404
				if (!prows.length) throw new ApiError(404, '上级分类不存在');
				parent = prows[0];
			}
			const level = parent ? parent.level + 1 : 1;
			if (level > 3) throw new ApiError(400, '最多支持三级分类');
			const [dup] = await conn.query('SELECT id FROM categories WHERE name = ? AND parent_id <=> ?', [name, parent ? parent.id : null]);
			if (dup.length) throw new ApiError(400, `同级下已存在同名分类`);
			try {
				[r] = await conn.query('INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)', [name, level, parent ? parent.id : null, auth.username, auth.username]);
			} catch (e) {
				// 同级同名唯一键兜底：并发竞态时映射为 400
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `同级下已存在同名分类`);
				throw e;
			}
			await conn.commit();
		} catch (e) {
			await conn.rollback();
			throw e;
		} finally {
			conn.release();
		}
		// 与 Rust 后端一致：返回完整 Category（含 parent_name、审计字段与时间）
		const [full] = await pool.query(`${CAT_SELECT} WHERE c.id = ?`, [r.insertId]);
		return send(res, 200, full[0]);
	}
	if (p === '/api/categories/import' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:categories:import');
		// 与 Rust 后端一致：items 必填且为数组（缺失时 400，不再静默当空导入）
		if (!Array.isArray(body.items)) throw new ApiError(400, 'items 必填且必须为数组');
		const items = body.items;
		// 与 Rust 后端一致：字段为 parent；名称索引支持后续行引用本文件新建的上级。
		// categories.name 为 utf8mb4_unicode_ci（大小写不敏感），上级解析、文件内去重
		// 与快照查重必须同样按小写归一，否则 "Kg"/"kg" 的预检结果与唯一键行为分裂
		const [all] = await pool.query('SELECT id, name, level, parent_id FROM categories');
		const by_name = new Map();
		for (const r of all) {
			const lc = r.name.toLowerCase();
			if (!by_name.has(lc)) by_name.set(lc, []);
			by_name.get(lc).push(r);
		}
		let created = 0;
		const failed = [];
		const seen = new Set();
		// 整体事务：任一行 SQL 出错则全部回滚，避免半截导入
		const conn = await pool.getConnection();
		try {
			await conn.beginTransaction();
			for (let i = 0; i < items.length; i++) {
				const it = items[i];
				const name = String(it.name ?? '').trim();
				// 与 Rust CatImportItem 一致：仅认 parent 字段（不设 parent_name 回退——
				// 回退会让"仅含 parent_name 的行"在 Node 挂上级、Rust 落根分类，双端数据静默分叉）
				const parent = String(it.parent ?? '').trim();
				const cols = [name, parent];
				if (!name) {
					failed.push({ row: i + 1, cols, reason: '名称（必填）未填写' });
					continue;
				}
				// 与后端同口径：名称按字符计超长（utf8mb4 VARCHAR(64) 按字符），按行记失败而非撞 1406 整单回滚
				if ([...name].length > 64) {
					failed.push({ row: i + 1, cols, reason: '分类名称最长 64 位' });
					continue;
				}
				let parent_id = null;
				let level = 1;
				if (parent) {
					const v = by_name.get(parent.toLowerCase()) || [];
					if (!v.length) {
						failed.push({ row: i + 1, cols, reason: `上级分类「${parent}」不存在` });
						continue;
					}
					if (v.length > 1) {
						failed.push({ row: i + 1, cols, reason: `上级分类「${parent}」名称不唯一` });
						continue;
					}
					if (v[0].level >= 3) {
						failed.push({ row: i + 1, cols, reason: '最多支持三级分类' });
						continue;
					}
					parent_id = v[0].id;
					level = v[0].level + 1;
				}
				const key = name.toLowerCase() + '|' + parent_id;
				if (seen.has(key)) {
					failed.push({ row: i + 1, cols, reason: '文件内同级名称重复' });
					continue;
				}
				seen.add(key);
				// 与 Rust 后端一致：锁上级行 FOR UPDATE，与"删除上级分类"串行化，
				// 防止上级在插入前被并发删除产生悬空 parent_id（该列无外键兜底）；
				// 上级已不存在则该行失败，并释放文件内去重占位
				if (parent_id) {
					const [alive] = await conn.query('SELECT id FROM categories WHERE id = ? FOR UPDATE', [parent_id]);
					if (!alive.length) {
						seen.delete(key);
						failed.push({ row: i + 1, cols, reason: `上级分类「${parent}」不存在` });
						continue;
					}
				}
				const name_lc = name.toLowerCase();
				if (all.some((r) => r.name.toLowerCase() === name_lc && r.parent_id === parent_id)) {
					// 该行未插入，释放文件内去重占位（对齐 Rust：否则后续同名行误报"文件内重复"）
					seen.delete(key);
					failed.push({ row: i + 1, cols, reason: '同级下已存在同名分类' });
					continue;
				}
				let r;
				try {
					[r] = await conn.query('INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)', [name, level, parent_id, auth.username, auth.username]);
				} catch (e) {
					// 同级同名唯一键兜底：并发竞态冲突按行记录失败，不影响其余行（与 Rust 后端一致）
					if (e.code === 'ER_DUP_ENTRY') {
						// 插入未生效，释放文件内去重占位（与 Rust 唯一键兜底分支一致）
						seen.delete(key);
						failed.push({ row: i + 1, cols, reason: '同级下已存在同名分类' });
						continue;
					}
					throw e;
				}
				// 新分类按小写归一入名称索引，供后续行作为上级引用（与上方索引口径一致）
				if (!by_name.has(name_lc)) by_name.set(name_lc, []);
				by_name.get(name_lc).push({ id: r.insertId, name, level, parent_id });
				created++;
			}
			await conn.commit();
		} catch (e) {
			await conn.rollback();
			throw e;
		} finally {
			conn.release();
		}
		return send(res, 200, { total: items.length, created, failed });
	}
	mm = p.match(/^\/api\/categories\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:categories:update');
			const name = expectStrReq(body.name, '分类名称').trim();
			if (!name) throw new ApiError(400, '分类名称不能为空');
			// 与 create 一致：VARCHAR(64) 字符口径（chars().count()），超长直接 400 避免 1406→500
			if ([...name].length > 64) throw new ApiError(400, '分类名称最长 64 位');
			const [row] = await pool.query('SELECT parent_id FROM categories WHERE id = ?', [id]);
			if (!row.length) throw new ApiError(404, '分类不存在');
			const [dup] = await pool.query('SELECT id FROM categories WHERE name = ? AND parent_id <=> ? AND id <> ?', [name, row[0].parent_id, id]);
			if (dup.length) throw new ApiError(400, `同级下已存在同名分类`);
			try {
				// FOUND_ROWS 默认语义下 affectedRows 为匹配行数：并发删除时匹配 0 行 → 404，
				// 否则会走到下方回查得空结果、返回 200 空体（Rust 经 get_one 兜底为 404）
				const [upd] = await pool.query('UPDATE categories SET name = ?, updated_by = ? WHERE id = ?', [name, auth.username, id]);
				if (!upd.affectedRows) throw new ApiError(404, '分类不存在');
			} catch (e) {
				// 同级同名唯一键兜底：并发竞态时映射为 400
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `同级下已存在同名分类`);
				throw e;
			}
			// 与 Rust 后端一致：返回完整 Category（含 parent_name、审计字段与时间）
			const [full] = await pool.query(`${CAT_SELECT} WHERE c.id = ?`, [id]);
			// 回查兜底 404（与 Rust get_one 口径一致，防极端窗口下 200 空体）
			if (!full.length) throw new ApiError(404, '分类不存在');
			return send(res, 200, full[0]);
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:categories:delete');
			// 与 Rust 后端一致：锁本行 FOR UPDATE 后再做子分类/商品引用检查与删除——
			// 与"新建子分类/在该分类下建商品"串行化，防止检查通过后并发插入引用
			// 产生悬空 parent_id / category_id（该列无外键兜底）
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				const [self] = await conn.query('SELECT id FROM categories WHERE id = ? FOR UPDATE', [id]);
				if (!self.length) throw new ApiError(404, '分类不存在');
				const [kids] = await conn.query('SELECT id FROM categories WHERE parent_id = ? LIMIT 1', [id]);
				if (kids.length) throw new ApiError(400, '该分类下还有子分类，请先删除子分类');
				// 与 Rust 后端一致：分类被商品引用时禁止删除
				const [used] = await conn.query('SELECT id FROM products WHERE category_id = ? LIMIT 1', [id]);
				if (used.length) throw new ApiError(400, '该分类下还有商品，不可删除');
				await conn.query('DELETE FROM categories WHERE id = ?', [id]);
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			return send(res, 204);
		}
	}

	// ---- 商品 ----
	const PROD_SELECT = `SELECT p.id, p.code, p.name, p.category_id, c.name AS category_name, p.product_type,
		p.unit, p.spec, p.brand, p.multi_unit,
		(SELECT pb.barcode FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.is_primary = 1 LIMIT 1) AS barcode,
		(SELECT COUNT(*) FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.is_primary = 0) AS extra_count,
		(SELECT COUNT(*) FROM product_units pu WHERE pu.product_id = p.id) AS units_count,
		p.created_by, p.updated_by,
		DATE_FORMAT(p.created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
		DATE_FORMAT(p.updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
		FROM products p LEFT JOIN categories c ON c.id = p.category_id`;

	// 条码录入：主条码 + 附加条码；去空、去重；无主条码时第一条附加升为主条码
	function normalizeBarcodes(primary, extras) {
		const out = [];
		const seen = new Set();
		const push = (raw, isPrimary) => {
			const b = String(raw ?? '').trim();
			if (!b) return;
			// 条码列 VARCHAR(64)：超长先 400，避免 MySQL 1406 变 500
			if ([...b].length > 64) throw new ApiError(400, '条码最长 64 位');
			if (seen.has(b)) throw new ApiError(400, `条码「${b}」重复`);
			seen.add(b);
			out.push({ barcode: b, is_primary: isPrimary });
		};
		push(primary, 1);
		for (const e of Array.isArray(extras) ? extras : []) push(e, 0);
		if (out.length && !out.some((x) => x.is_primary === 1)) out[0].is_primary = 1;
		return out;
	}

	async function checkBarcodesUnique(list, excludeProductId) {
		for (const it of list) {
			const [dup] = await pool.query(
				'SELECT product_id FROM product_barcodes WHERE barcode = ? AND product_id <> ?',
				[it.barcode, excludeProductId || 0]
			);
			if (dup.length) throw new ApiError(400, `条码「${it.barcode}」已被其他商品使用`);
		}
	}

	// 多单位转换链：校验并归一化（须在事务连接上调用，被引用单位行 FOR UPDATE，
	// 与 Rust 端 validate_unit_chain 同规则同文案）。
	// 规则：首级源单位固定为基本单位、后续级源单位为上一级目标；整条链单位不得重复；
	// 计重商品首级 计重→计数（毛重/皮重 > 0 且毛重 > 皮重，净重自动算），后续级 计数→计数（qty > 0）；
	// 计数商品各级 计数→计数（qty > 0）；不允许 计重→计重（units 内置 base_rate，/api/units/convert 已覆盖）
	async function validateUnitChain(conn, productType, baseUnit, units) {
		const list = Array.isArray(units) ? units : [];
		if (!list.length) throw new ApiError(400, '请至少配置一级多单位转换');
		const out = [];
		const used = new Set([baseUnit]);
		let prevTo = baseUnit;
		for (let i = 0; i < list.length; i++) {
			const u = list[i] || {};
			const to = String(u.to_unit ?? '').trim();
			if (!to) throw new ApiError(400, `第 ${i + 1} 级转换的目标单位不能为空`);
			if (used.has(to)) throw new ApiError(400, `转换链中单位「${to}」重复`);
			used.add(to);
			const [fromRows] = await conn.query('SELECT unit_type FROM units WHERE name = ? FOR UPDATE', [prevTo]);
			if (!fromRows.length) throw new ApiError(400, `单位「${prevTo}」不存在，请先在单位维护中添加`);
			const fromType = fromRows[0].unit_type;
			const [toRows] = await conn.query('SELECT unit_type FROM units WHERE name = ? FOR UPDATE', [to]);
			if (!toRows.length) throw new ApiError(400, `单位「${to}」不存在，请先在单位维护中添加`);
			const toType = toRows[0].unit_type;
			let qty = 0;
			let gross = null;
			let tare = null;
			let net = null;
			if (productType === 'weight' && i === 0) {
				// 计重商品首级：计重→计数，输入毛重/皮重，净重自动算
				if (fromType !== 'weight') throw new ApiError(400, '计重商品的基本单位须为计重单位');
				if (toType === 'weight') throw new ApiError(400, '计重单位之间已有内置换算比例，无需建立计重到计重的转换');
				gross = Number(u.gross_weight);
				// 皮重可留空（缺省 0，净重即毛重；与 Rust unwrap_or(0.0) 同口径）
				tare = u.tare_weight == null ? 0 : Number(u.tare_weight);
				if (!(gross > 0)) throw new ApiError(400, '毛重须大于 0');
				// is_finite 检查置于既有比较后：JSON.parse('1e400') 产出 Infinity 会穿透 > 比较，
				// 须显式拦截防无穷值入库（与 Rust 防御性钉住同文案）
				if (!Number.isFinite(gross)) throw new ApiError(400, '毛重须为有限数值');
				if (!(tare >= 0)) throw new ApiError(400, '皮重须为不小于 0 的数值');
				if (!Number.isFinite(tare)) throw new ApiError(400, '皮重须为有限数值');
				if (!(gross > tare)) throw new ApiError(400, '毛重须大于皮重');
				net = gross - tare;
			} else {
				// 其余级（及计数商品全部级）：计数→计数 的数量倍数
				if (toType === 'weight') throw new ApiError(400, '计数类转换只能使用计数单位');
				if (fromType !== 'count' || toType !== 'count') throw new ApiError(400, `第 ${i + 1} 级转换须为计数单位之间的转换`);
				qty = Number(u.qty);
				if (!(qty > 0)) throw new ApiError(400, `第 ${i + 1} 级转换的数量倍数须大于 0`);
				// is_finite 检查置于既有比较后（同毛重/皮重口径）
				if (!Number.isFinite(qty)) throw new ApiError(400, `第 ${i + 1} 级转换的数量倍数须为有限数值`);
			}
			out.push({ sort_order: i, from_unit: prevTo, to_unit: to, qty, gross_weight: gross, tare_weight: tare, net_weight: net });
			prevTo = to;
		}
		return out;
	}

	// 转换链行插入（须在事务连接上执行）
	async function insertUnitChain(conn, productId, chain, username) {
		for (const r of chain) {
			await conn.query(
				'INSERT INTO product_units (product_id, sort_order, from_unit, to_unit, qty, gross_weight, tare_weight, net_weight, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
				[productId, r.sort_order, r.from_unit, r.to_unit, r.qty, r.gross_weight, r.tare_weight, r.net_weight, username, username]
			);
		}
	}

	if (p === '/api/products' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:maintenance');
		const cid = url.searchParams.get('category_id');
		const q = String(url.searchParams.get('q') || '').trim();
		let sql = PROD_SELECT + ' WHERE 1 = 1';
		const args = [];
		if (cid) {
			// 分类过滤含后代：点一级/二级分类时列出其下所有层级挂载的商品（与 Rust 端一致，最多三级递归两层）
			sql +=
				' AND (p.category_id = ? OR p.category_id IN (SELECT c2.id FROM categories c2 WHERE c2.parent_id = ?) OR p.category_id IN (SELECT c3.id FROM categories c3 WHERE c3.parent_id IN (SELECT c2b.id FROM categories c2b WHERE c2b.parent_id = ?)))';
			args.push(cid, cid, cid);
		}
		if (q) {
			// 与 Rust 一致：搜索词转义 LIKE 通配符（% / _ 按字面匹配）
			sql += ' AND (p.name LIKE ? ESCAPE \'\\\\\' OR p.spec LIKE ? ESCAPE \'\\\\\' OR EXISTS (SELECT 1 FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.barcode LIKE ? ESCAPE \'\\\\\'))';
			const like = `%${escapeLike(q)}%`;
			args.push(like, like, like);
		}
		sql += ' ORDER BY p.id';
		const paging = parsePaging(url);
		if (paging) {
			const [cnt] = await pool.query(`SELECT COUNT(*) AS n FROM (${sql}) AS t`, args);
			const [rows] = await pool.query(`${sql} LIMIT ? OFFSET ?`, [...args, paging.page_size, (paging.page - 1) * paging.page_size]);
			return send(res, 200, { items: rows, total: cnt[0].n, ...paging });
		}
		const [rows] = await pool.query(sql, args);
		return send(res, 200, rows);
	}
	if (p === '/api/products' && m === 'POST') {
		const auth = await getAuth(req);
		const type = body.product_type;
		if (type === 'weight') await requirePerm(auth, 'btn:maintenance:create_weight');
		else if (type === 'count') await requirePerm(auth, 'btn:maintenance:create_count');
		else throw new ApiError(400, 'product_type 必须为 weight 或 count');
		const name = expectStrReq(body.name, '商品名称').trim();
		if (!name) throw new ApiError(400, '商品名称不能为空');
		// name/spec/brand 列 VARCHAR(128)：超长先 400（码点口径），避免 MySQL 1406 变 500
		if ([...name].length > 128) throw new ApiError(400, '商品名称最长 128 位');
		const cid = Number(body.category_id);
		if (!cid) throw new ApiError(400, '请选择分类');
		const [cat] = await pool.query('SELECT id FROM categories WHERE id = ? AND level = 3', [cid]);
		// 与 Rust 后端一致：分类不存在返回 404；存在但非三级分类返回 400（商品只能挂三级分类）
		if (!cat.length) {
			const [any] = await pool.query('SELECT id FROM categories WHERE id = ?', [cid]);
			if (!any.length) throw new ApiError(404, '分类不存在');
			throw new ApiError(400, '商品只能挂在三级分类下');
		}
		const [dup] = await pool.query('SELECT id FROM products WHERE name = ? AND category_id = ?', [name, cid]);
		if (dup.length) throw new ApiError(400, `该分类下已存在同名商品「${name}」`);
		const unit = String(body.unit ?? '').trim();
		if (!unit) throw new ApiError(400, '基本单位不能为空');
		const spec = String(body.spec ?? '').trim();
		if ([...spec].length > 128) throw new ApiError(400, '规格最长 128 位');
		const brand = String(body.brand ?? '').trim();
		if ([...brand].length > 128) throw new ApiError(400, '品牌最长 128 位');
		{
			const [u] = await pool.query('SELECT unit_type FROM units WHERE name = ?', [unit]);
			if (!u.length) throw new ApiError(400, `单位「${unit}」不存在，请先在单位维护中添加`);
			if (u[0].unit_type !== (type === 'weight' ? 'weight' : 'count')) {
				// 与 Rust POST 路径同文案（原带"是计重/计数单位"前缀与 Rust 分叉）
				throw new ApiError(400, `单位「${unit}」与商品类型不匹配`);
			}
		}
		// 商品编码：SP + 10 位序号，经 product_code_seq 行锁原子取号（避免并发下 MAX+1 重复）
		// LAST_INSERT_ID() 是连接级状态，取号必须用同一连接
		const seqConn = await pool.getConnection();
		let code;
		try {
			await seqConn.query('UPDATE product_code_seq SET n = LAST_INSERT_ID(n + 1) WHERE id = 1');
			const [[{ n }]] = await seqConn.query('SELECT LAST_INSERT_ID() AS n');
			code = 'SP' + String(n).padStart(10, '0');
		} finally {
			seqConn.release();
		}
		const bcList = normalizeBarcodes(body.barcode, body.barcodes);
		await checkBarcodesUnique(bcList, 0);
		// 与 Rust 后端一致：商品与条码在同一事务写入；条码唯一键冲突(ER_DUP_ENTRY)映射为 400。
		// 分类/单位存在性检查在事务内 FOR UPDATE：与"删除分类、单位改名/删除"串行化，
		// 防止检查通过后被引用对象被并发修改/删除产生悬空引用。
		// 锁序须为 分类→单位（与 Rust/units/categories 路由一致），避免锁序反转死锁环
		const conn = await pool.getConnection();
		let insertId;
		try {
			await conn.beginTransaction();
			const [cat] = await conn.query('SELECT id FROM categories WHERE id = ? AND level = 3 FOR UPDATE', [cid]);
			if (!cat.length) {
				const [any] = await conn.query('SELECT id FROM categories WHERE id = ?', [cid]);
				if (!any.length) throw new ApiError(404, '分类不存在');
				throw new ApiError(400, '商品只能挂在三级分类下');
			}
			const [u] = await conn.query('SELECT unit_type FROM units WHERE name = ? FOR UPDATE', [unit]);
			if (!u.length) throw new ApiError(400, `单位「${unit}」不存在，请先在单位维护中添加`);
			const want = type === 'weight' ? 'weight' : 'count';
			if (u[0].unit_type !== want) {
				throw new ApiError(400, `单位「${unit}」与商品类型不匹配`);
			}
			// 多单位转换链：事务内校验归一化（单位行 FOR UPDATE），与商品同事务落库
			const multi = body.multi_unit === true;
			const chain = multi ? await validateUnitChain(conn, type, unit, body.units) : [];
			const [ins] = await conn.query(
				'INSERT INTO products (code, name, category_id, product_type, unit, spec, brand, multi_unit, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)',
				[code, name, cid, type, unit, spec, brand, multi, auth.username, auth.username]
			).catch((e) => {
				// 同分类同名唯一键兜底：并发竞态时映射为 400
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `该分类下已存在同名商品「${name}」`);
				throw e;
			});
			insertId = ins.insertId;
			for (const it of bcList) {
				try {
					await conn.query(
						'INSERT INTO product_barcodes (product_id, barcode, is_primary) VALUES (?, ?, ?)',
						[insertId, it.barcode, it.is_primary]
					);
				} catch (e) {
					if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `条码「${it.barcode}」已被其他商品使用`);
					throw e;
				}
			}
			// 多单位转换链落库（未开启多单位时 chain 为空，不写）
			await insertUnitChain(conn, insertId, chain, auth.username);
			await conn.commit();
		} catch (e) {
			await conn.rollback();
			throw e;
		} finally {
			conn.release();
		}
		const [rows] = await pool.query(PROD_SELECT + ' WHERE p.id = ?', [insertId]);
		return send(res, 200, rows[0]);
	}
	mm = p.match(/^\/api\/products\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		if (m === 'GET') {
			await requirePerm(auth, 'menu:maintenance');
			const [rows] = await pool.query(PROD_SELECT + ' WHERE p.id = ?', [id]);
			if (!rows.length) throw new ApiError(404, '商品不存在');
			const [pbs] = await pool.query(
				'SELECT barcode FROM product_barcodes WHERE product_id = ? ORDER BY is_primary DESC, id',
				[id]
			);
			const [pus] = await pool.query(
				'SELECT sort_order, from_unit, to_unit, qty, gross_weight, tare_weight, net_weight FROM product_units WHERE product_id = ? ORDER BY sort_order',
				[id]
			);
			return send(res, 200, { ...rows[0], barcodes: pbs.map((x) => x.barcode), units: pus });
		}
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:maintenance:update');
			const [rows] = await pool.query('SELECT product_type FROM products WHERE id = ?', [id]);
			if (!rows.length) throw new ApiError(404, '商品不存在');
			const type = rows[0].product_type;
			const name = expectStrReq(body.name, '商品名称').trim();
			if (!name) throw new ApiError(400, '商品名称不能为空');
			// name/spec/brand 列 VARCHAR(128)：超长先 400（码点口径），避免 MySQL 1406 变 500
			if ([...name].length > 128) throw new ApiError(400, '商品名称最长 128 位');
			const cid = Number(body.category_id);
			if (!cid) throw new ApiError(400, '请选择分类');
			const [cat] = await pool.query('SELECT id FROM categories WHERE id = ? AND level = 3', [cid]);
			// 与 Rust 后端一致：分类不存在返回 404；存在但非三级分类返回 400（商品只能挂三级分类）
			if (!cat.length) {
				const [any] = await pool.query('SELECT id FROM categories WHERE id = ?', [cid]);
				if (!any.length) throw new ApiError(404, '分类不存在');
				throw new ApiError(400, '商品只能挂在三级分类下');
			}
			const [dup] = await pool.query('SELECT id FROM products WHERE name = ? AND category_id = ? AND id <> ?', [name, cid, id]);
			if (dup.length) throw new ApiError(400, `该分类下已存在同名商品「${name}」`);
			const unit = String(body.unit ?? '').trim();
			if (!unit) throw new ApiError(400, '基本单位不能为空');
			const spec = String(body.spec ?? '').trim();
			if ([...spec].length > 128) throw new ApiError(400, '规格最长 128 位');
			const brand = String(body.brand ?? '').trim();
			if ([...brand].length > 128) throw new ApiError(400, '品牌最长 128 位');
			{
				const [u] = await pool.query('SELECT unit_type FROM units WHERE name = ?', [unit]);
				if (!u.length) throw new ApiError(400, `单位「${unit}」不存在，请先在单位维护中添加`);
				if (u[0].unit_type !== (type === 'weight' ? 'weight' : 'count')) {
					throw new ApiError(400, `单位「${unit}」与商品类型不匹配`);
				}
			}
			const bcList = normalizeBarcodes(body.barcode, body.barcodes);
			await checkBarcodesUnique(bcList, id);
			// 与 Rust 后端一致：商品更新与条码重写在同一事务；条码唯一键冲突映射为 400。
			// 分类/单位存在性检查在事务内 FOR UPDATE，锁序为 分类→单位→商品自身行
			// （与 Rust products update 一致），避免与"删除分类/单位改名删除"形成死锁环；
			// 自身行锁串行化并发编辑，防止条码「全删重插」交错产生多条 is_primary=1
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				const [cat] = await conn.query('SELECT id FROM categories WHERE id = ? AND level = 3 FOR UPDATE', [cid]);
				if (!cat.length) {
					const [any] = await conn.query('SELECT id FROM categories WHERE id = ?', [cid]);
					if (!any.length) throw new ApiError(404, '分类不存在');
					throw new ApiError(400, '商品只能挂在三级分类下');
				}
				const [dup] = await conn.query('SELECT id FROM products WHERE name = ? AND category_id = ? AND id <> ?', [name, cid, id]);
				if (dup.length) throw new ApiError(400, `该分类下已存在同名商品「${name}」`);
				const [u] = await conn.query('SELECT unit_type FROM units WHERE name = ? FOR UPDATE', [unit]);
				if (!u.length) throw new ApiError(400, `单位「${unit}」不存在，请先在单位维护中添加`);
				if (u[0].unit_type !== (type === 'weight' ? 'weight' : 'count')) {
					throw new ApiError(400, `单位「${unit}」与商品类型不匹配`);
				}
				// 多单位转换链：事务内校验归一化（单位行 FOR UPDATE）。
				// 须在商品自身行写入前完成，保持「分类→单位→商品」锁序与 Rust 端一致
				const multi = body.multi_unit === true;
				const chain = multi ? await validateUnitChain(conn, type, unit, body.units) : [];
				// 商品自身行锁兼作并发删除兜底：影响 0 行时不能返回 200 空体（Rust 为 404）
				const [upd] = await conn.query(
					'UPDATE products SET name = ?, category_id = ?, unit = ?, spec = ?, brand = ?, multi_unit = ?, updated_by = ? WHERE id = ?',
					[name, cid, unit, spec, brand, multi, auth.username, id]
				).catch((e) => {
					// 同分类同名唯一键兜底：并发竞态时映射为 400
					if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `该分类下已存在同名商品「${name}」`);
					throw e;
				});
				if (!upd.affectedRows) throw new ApiError(404, '商品不存在');
				await conn.query('DELETE FROM product_barcodes WHERE product_id = ?', [id]);
				for (const it of bcList) {
					try {
						await conn.query(
							'INSERT INTO product_barcodes (product_id, barcode, is_primary) VALUES (?, ?, ?)',
							[id, it.barcode, it.is_primary]
						);
					} catch (e) {
						if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `条码「${it.barcode}」已被其他商品使用`);
						throw e;
					}
				}
				// 重写多单位转换链：先清旧行再按新链写入（未开启多单位时只清不写）
				await conn.query('DELETE FROM product_units WHERE product_id = ?', [id]);
				await insertUnitChain(conn, id, chain, auth.username);
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			const [out] = await pool.query(PROD_SELECT + ' WHERE p.id = ?', [id]);
			return send(res, 200, out[0]);
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:maintenance:delete');
			const [rows] = await pool.query('SELECT id FROM products WHERE id = ?', [id]);
			if (!rows.length) throw new ApiError(404, '商品不存在');
			// 与 Rust 一致：条码与商品在同一事务删除，避免"删条码成功、删商品失败"留下孤儿条码占唯一键
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				// 先锁商品自身行再删条码：与 update「商品→条码」锁序一致，避免死锁环；兼作并发删除兜底
				const [selfRow] = await conn.query('SELECT id FROM products WHERE id = ? FOR UPDATE', [id]);
				if (!selfRow.length) throw new ApiError(404, '商品不存在');
				// product_units.product_id 外键 ON DELETE CASCADE：商品删除时转换链行随之静默解绑——预期语义；
				// 条码无外键，须同事务显式删除避免孤儿条码占唯一键
				await conn.query('DELETE FROM product_barcodes WHERE product_id = ?', [id]);
				// affectedRows 判定：持锁后正常必 >0，为 0 说明并发删除竞态，返回 404 而非假 204
				const [del] = await conn.query('DELETE FROM products WHERE id = ?', [id]);
				if (!del.affectedRows) throw new ApiError(404, '商品不存在');
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			return send(res, 204);
		}
	}

	// ---- 批次属性模版 ----
	if (p === '/api/batch-templates' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:batch_template');
		// 与 Rust 后端一致：数据范围 all/own/none（is_admin 以库中实时角色为准）
		const info = await loadUserInfo(auth.id);
		const perms = info.permissions;
		const scope = info.is_admin || perms.includes('data:batch_template:all') ? 'all'
			: perms.includes('data:batch_template:own') ? 'own' : 'none';
		if (scope === 'none') return send(res, 200, []);
		const q = String(url.searchParams.get('q') || '').trim();
		let sql = `SELECT t.id, t.name, t.remark,
			 (SELECT COUNT(*) FROM batch_template_attrs a WHERE a.template_id = t.id) AS attr_count,
			 (SELECT COUNT(*) FROM batch_product_templates b WHERE b.template_id = t.id) AS bound_count,
			 t.created_by, t.updated_by,
			 DATE_FORMAT(t.created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
			 DATE_FORMAT(t.updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
		 FROM batch_templates t WHERE 1 = 1`;
		const args = [];
		if (q) {
			// 与 Rust 一致：搜索词转义 LIKE 通配符
			sql += ' AND t.name LIKE ? ESCAPE \'\\\\\'';
			args.push(`%${escapeLike(q)}%`);
		}
		if (scope === 'own') {
			sql += ' AND t.created_by = ?';
			args.push(auth.username);
		}
		sql += ' ORDER BY t.id';
		const paging = parsePaging(url);
		if (paging) {
			const [[{ n }]] = await pool.query(`SELECT COUNT(*) AS n FROM (${sql}) AS x`, args);
			const [rows] = await pool.query(`${sql} LIMIT ? OFFSET ?`, [...args, paging.page_size, (paging.page - 1) * paging.page_size]);
			return send(res, 200, { items: rows, total: n, ...paging });
		}
		const [rows] = await pool.query(sql, args);
		return send(res, 200, rows);
	}
	if (p === '/api/batch-templates' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:batch_template:create');
		const { name, remark } = validateBtTemplate(body);
		const attrs = validateBtAttrs(body.attrs);
		// 与 Rust 一致：模版+属性+候选值单事务写入
		const conn = await pool.getConnection();
		let templateId;
		try {
			await conn.beginTransaction();
			// 先查后插（与 units 同模式）：常规重名走 400，ER_DUP_ENTRY 仅兜底并发竞态
			const [dup] = await conn.query('SELECT id FROM batch_templates WHERE name = ? LIMIT 1', [name]);
			if (dup.length) throw new ApiError(400, `模版 ${name} 已存在`);
			const [ins] = await conn.query(
				'INSERT INTO batch_templates (name, remark, created_by, updated_by) VALUES (?, ?, ?, ?)',
				[name, remark, auth.username, auth.username]
			).catch((e) => {
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `模版 ${name} 已存在`);
				throw e;
			});
			templateId = ins.insertId;
			await insertBtAttrs(conn, templateId, attrs);
			await conn.commit();
		} catch (e) {
			await conn.rollback();
			throw e;
		} finally {
			conn.release();
		}
		return send(res, 200, { id: templateId });
	}
// 数据范围解析（与 Rust bt_scope 一致）：admin 或 data:batch_template:all → all；own → own；其余 none
function btScope(info) {
	return info.is_admin || info.permissions.includes('data:batch_template:all') ? 'all'
		: info.permissions.includes('data:batch_template:own') ? 'own' : 'none';
}

// 数据范围校验（与 Rust ensure_visible 一致）：none 或 own 且非本人创建 → 404「模版不存在」。
// 须在权限校验之后调用（403 优先），且 admin 恒可见
async function ensureBtVisible(auth, id) {
	const info = await loadUserInfo(auth.id);
	const scope = btScope(info);
	const [rows] = await pool.query('SELECT created_by FROM batch_templates WHERE id = ?', [id]);
	if (!rows.length) throw new ApiError(404, '模版不存在');
	if (scope === 'none' || (scope === 'own' && rows[0].created_by !== auth.username)) {
		throw new ApiError(404, '模版不存在');
	}
}

	mm = p.match(/^\/api\/batch-templates\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:batch_template:update');
			// 数据范围：own/none 范围访问他人模版一律 404（与 Rust H1 修复一致）
			await ensureBtVisible(auth, id);
		} else if (m === 'DELETE') {
			await requirePerm(auth, 'btn:batch_template:delete');
			await ensureBtVisible(auth, id);
		} else {
			await requirePerm(auth, 'menu:batch_template');
			await ensureBtVisible(auth, id);
		}
		const [tpl] = await pool.query(
			`SELECT name, remark, created_by, updated_by,
			 DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
			 DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
			 FROM batch_templates WHERE id = ?`,
			[id]
		);
		if (!tpl.length) throw new ApiError(404, '模版不存在');
		if (m === 'GET') {
			const [attrRows] = await pool.query(
				'SELECT id, name, attr_type, is_required, default_value, sort_order FROM batch_template_attrs WHERE template_id = ? ORDER BY sort_order, id',
				[id]
			);
			const attrs = [];
			for (const r of attrRows) {
				const [opts] = await pool.query(
					'SELECT option_value, sort_order FROM batch_template_attr_options WHERE attr_id = ? ORDER BY sort_order, id',
					[r.id]
				);
				attrs.push({ ...r, options: opts.map((o) => o.option_value) });
			}
			const [bound] = await pool.query(
				'SELECT b.product_id, p.name, p.code FROM batch_product_templates b JOIN products p ON p.id = b.product_id WHERE b.template_id = ? ORDER BY b.id',
				[id]
			);
			const t = tpl[0];
			return send(res, 200, {
				id,
				name: t.name,
				remark: t.remark,
				created_by: t.created_by,
				updated_by: t.updated_by,
				created_at: t.created_at,
				updated_at: t.updated_at,
				attrs,
				bound_products: bound.map((b) => ({ product_id: b.product_id, name: b.name, code: b.code })),
			});
		}
		if (m === 'PUT') {
			// 权限与数据范围已在入口处统一校验（403 优先、越权 404）
			const { name, remark } = validateBtTemplate(body);
			const attrs = validateBtAttrs(body.attrs);
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				// 锁模版自身行：与并发更新/删除/绑定串行化（与 Rust 一致）
				const [locked] = await conn.query('SELECT id FROM batch_templates WHERE id = ? FOR UPDATE', [id]);
				if (!locked.length) throw new ApiError(404, '模版不存在');
				const [dup] = await conn.query('SELECT id FROM batch_templates WHERE name = ? AND id <> ? LIMIT 1', [name, id]);
				if (dup.length) throw new ApiError(400, `模版 ${name} 已存在`);
				await conn.query(
					'UPDATE batch_templates SET name = ?, remark = ?, updated_by = ? WHERE id = ?',
					[name, remark, auth.username, id]
				).catch((e) => {
					if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `模版 ${name} 已存在`);
					throw e;
				});
				// 属性全量替换：删除触发候选值级联，再按入参顺序重写
				await conn.query('DELETE FROM batch_template_attrs WHERE template_id = ?', [id]);
				await insertBtAttrs(conn, id, attrs);
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			return send(res, 200, { id });
		}
		if (m === 'DELETE') {
			// 权限与数据范围已在入口处统一校验（403 优先、越权 404）
			// 删除保护与 Rust 一致：事务内锁模版行后 COUNT 绑定，>0 则 400 禁止删除
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				const [locked] = await conn.query('SELECT id FROM batch_templates WHERE id = ? FOR UPDATE', [id]);
				if (!locked.length) throw new ApiError(404, '模版不存在');
				const [[{ n }]] = await conn.query('SELECT COUNT(*) AS n FROM batch_product_templates WHERE template_id = ?', [id]);
				if (n > 0) throw new ApiError(400, `该模版已绑定 ${n} 个商品，请先解除绑定`);
				await conn.query('DELETE FROM batch_templates WHERE id = ?', [id]);
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			return send(res, 204);
		}
	}
	mm = p.match(/^\/api\/batch-templates\/(\d+)\/products$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		if (m === 'GET') {
			await requirePerm(auth, 'menu:batch_template');
			// 数据范围：越权访问他人模版一律 404（与 Rust 一致）
			await ensureBtVisible(auth, id);
			const q = String(url.searchParams.get('q') || '').trim();
			// 与 Rust 一致：名称/编码/规格 模糊；LEFT JOIN 标记 bound_template_id 供前端禁用他绑商品
			let sql = 'SELECT p.id, p.code, p.name, p.unit, p.spec, b.template_id AS bound_template_id FROM products p LEFT JOIN batch_product_templates b ON b.product_id = p.id';
			const args = [];
			if (q) {
				// 与 Rust 一致：搜索词转义 LIKE 通配符
				sql += ' WHERE (p.name LIKE ? ESCAPE \'\\\\\' OR p.code LIKE ? ESCAPE \'\\\\\' OR p.spec LIKE ? ESCAPE \'\\\\\')';
				const like = `%${escapeLike(q)}%`;
				args.push(like, like, like);
			}
			sql += ' ORDER BY p.id';
			const paging = parsePaging(url);
			if (paging) {
				const [[{ n }]] = await pool.query(`SELECT COUNT(*) AS n FROM (${sql}) AS x`, args);
				const [rows] = await pool.query(`${sql} LIMIT ? OFFSET ?`, [...args, paging.page_size, (paging.page - 1) * paging.page_size]);
				return send(res, 200, { items: rows, total: n, ...paging });
			}
			const [rows] = await pool.query(sql, args);
			return send(res, 200, rows);
		}
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:batch_template:bind');
			// 数据范围：越权绑定他人模版一律 404（与 Rust 一致）
			await ensureBtVisible(auth, id);
			// 与 Rust BindInput 对齐：product_ids 必填且为数组
			if (!Array.isArray(body.product_ids)) throw new ApiError(400, 'product_ids 必填且必须为数组');
			// 与 Rust 一致：id 必须为正整数；入参去重保持顺序
			const wanted = [];
			const seenIds = new Set();
			for (const raw of body.product_ids) {
				const pid = Number(raw);
				if (!Number.isInteger(pid) || pid <= 0) throw new ApiError(400, 'product_ids 含非法 id');
				if (!seenIds.has(pid)) {
					seenIds.add(pid);
					wanted.push(pid);
				}
			}
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				// 锁模版自身行：与删除保护（锁模版行 COUNT 后删）及并发绑定串行化（与 Rust 一致）
				const [locked] = await conn.query('SELECT id FROM batch_templates WHERE id = ? FOR UPDATE', [id]);
				if (!locked.length) throw new ApiError(404, '模版不存在');
				if (wanted.length) {
					const ph = wanted.map(() => '?').join(',');
					// 商品存在性按 id 升序 FOR UPDATE（全库锁序约定，防死锁环）
					const [found] = await conn.query(`SELECT id, name FROM products WHERE id IN (${ph}) ORDER BY id FOR UPDATE`, wanted);
					if (found.length !== wanted.length) {
						const foundIds = new Set(found.map((r) => r.id));
						const missing = wanted.filter((x) => !foundIds.has(x));
						throw new ApiError(400, `商品不存在（id: ${missing.join(', ')}）`);
					}
					// 已被其他模版占用的商品 → 400 指明商品名（product_id UNIQUE 兜底并发窗口）
					const [taken] = await conn.query(
						`SELECT b.product_id, p.name, t.name AS tpl_name, b.template_id
						 FROM batch_product_templates b
						 JOIN products p ON p.id = b.product_id
						 JOIN batch_templates t ON t.id = b.template_id
						 WHERE b.product_id IN (${ph})`,
						wanted
					);
					for (const r of taken) {
						if (r.template_id !== id) {
							throw new ApiError(400, `商品「${r.name}」已绑定模版「${r.tpl_name}」，请先解除绑定`);
						}
					}
				}
				// 差集：删除不在目标集合的现有绑定
				if (!wanted.length) {
					await conn.query('DELETE FROM batch_product_templates WHERE template_id = ?', [id]);
				} else {
					await conn.query(
						`DELETE FROM batch_product_templates WHERE template_id = ? AND product_id NOT IN (${wanted.map(() => '?').join(',')})`,
						[id, ...wanted]
					);
				}
				// 差集：插入缺失的绑定——已绑定本模版的行先 INSERT IGNORE 跳过（全量保存时入参常含现有绑定，
				// 直接 INSERT 会撞 product_id UNIQUE 误报"已绑定其他模版"）；仍冲突 = 并发窗口被其他模版抢占
				for (const pid of wanted) {
					await conn.query('INSERT IGNORE INTO batch_product_templates (template_id, product_id) VALUES (?, ?)', [id, pid]);
					// IGNORE 吞掉冲突后检查是否真的插入成功；未插入 = 该商品已被其他模版绑定
					const [ins] = await conn.query(
						'SELECT COUNT(*) AS cnt FROM batch_product_templates WHERE template_id = ? AND product_id = ?',
						[id, pid]
					);
					if (!ins[0].cnt) {
						const [pr] = await pool.query('SELECT name FROM products WHERE id = ?', [pid]);
						throw new ApiError(400, `商品「${pr.length ? pr[0].name : pid}」已绑定其他模版`);
					}
				}
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			return send(res, 200, { id, bound: wanted.length });
		}
	}

	// ---- 用户 ----
	if (p === '/api/users' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:permission:users');
		const USER_SELECT = `SELECT id, username, display_name, role, created_by, updated_by,
			 DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
			 DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
			 FROM users`;
		const paging = parsePaging(url);
		let rows;
		if (paging) {
			const [[{ n }]] = await pool.query(`SELECT COUNT(*) AS n FROM (${USER_SELECT}) AS t`);
			[rows] = await pool.query(`${USER_SELECT} ORDER BY id LIMIT ? OFFSET ?`, [paging.page_size, (paging.page - 1) * paging.page_size]);
			for (const r of rows) r.roles = await userRoleCodes(r.id);
			return send(res, 200, { items: rows, total: n, ...paging });
		}
		[rows] = await pool.query(`${USER_SELECT} ORDER BY id`);
		for (const r of rows) r.roles = await userRoleCodes(r.id);
		return send(res, 200, rows);
	}
	// 与 Rust 后端一致：角色用 role_ids；导入场景兼容 roles(码数组)/role(码字符串)
	// db 参数用于在导入事务中复用同一连接（必须是连接池或连接对象，勿传其他值）
	// actor 用于审计字段 created_by/updated_by（与 Rust 一致）
	// 与 Rust 后端一致：role_ids 去重；插用户与绑角色在同一事务内，
	// 绑定失败补偿删除已插用户行，避免孤儿用户/报失败但数据已落库。
	// ownTx=false 供导入场景：调用方已开事务，本函数不自行 commit/rollback。
	async function createUser(it, db = pool, actor = '', ownTx = true) {
		// 与 Rust 后端一致：密码字段为 String，非字符串拒绝 422（否则 bcrypt 类型守卫抛错 → 500）
		if (it.password !== undefined && it.password !== null && typeof it.password !== 'string') {
			throw new ApiError(422, '密码格式不正确');
		}
		const hash = await bcrypt.hash(String(it.password || ''), 10);
		let legacy = 'operator';
		const seen = new Set();
		const ids = [];
		const push = (code) => {
			// 大小写不敏感比较（对齐 Rust eq_ignore_ascii_case）：角色查找走 ci，
			// code 可能为 "ADMIN" 等变体，精确匹配会令 legacy role 落 'operator' 与 Rust 分叉
			if (String(code).toLowerCase() === 'admin') legacy = 'admin';
		};
		// 与 Rust 接受面逐字段对齐（约束 19）：create 场景仅认 role_ids（Rust CreateUser）、
		// import 场景仅认 role 字符串（Rust UserImportItem）；其余字段与 serde 一样静默忽略、
		// 不绑定——已删除旧单方面 roles[]/跨场景兼容，避免"同请求双端均 200 但 Node 绑角色、
		// Rust 不绑"的数据静默分叉
		if (ownTx) {
			if (Array.isArray(it.role_ids)) {
				for (const rid of it.role_ids) {
					// 去重：重复 role_id 会撞 uk_user_role 唯一键（与 Rust create 一致）
					if (seen.has(rid)) continue;
					seen.add(rid);
					const [rr] = await db.query('SELECT id, code FROM roles WHERE id = ?', [rid]);
					if (!rr[0]) throw new ApiError(400, `角色 ${rid} 不存在`);
					ids.push(rr[0].id);
					push(rr[0].code);
				}
			}
		} else if (typeof it.role === 'string' && it.role.trim()) {
			const code = it.role.trim();
			const [rr] = await db.query('SELECT id, code FROM roles WHERE code = ?', [code]);
			// 与 Rust 后端一致：角色编码不存在时报错（导入场景按行失败）
			if (!rr[0]) throw new ApiError(400, `角色「${code}」不存在`);
			if (!seen.has(rr[0].id)) {
				seen.add(rr[0].id);
				ids.push(rr[0].id);
			}
			push(rr[0].code);
		}
		const username = String(it.username ?? '').trim();
		// 与 Rust 后端一致：display_name 缺省/空时存空串（而非用户名）
		const display = String(it.display_name ?? '').trim();
		const run = async (conn) => {
			let r;
			try {
				[r] = await conn.query('INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?)', [username, hash, display, legacy, actor, actor]);
			} catch (e) {
				// 与 Rust 后端一致：并发下唯一键冲突（1062）兜底为 400 而非 500
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `用户名 ${username} 已存在`);
				throw e;
			}
			for (const id of ids) {
				try {
					await conn.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [r.insertId, id]);
				} catch (e) {
					// 与 Rust 后端一致：角色绑定失败撤掉已插入的用户，避免悬空；
					// 1062/1452 映射为 400（角色被并发删除等）
					await conn.query('DELETE FROM users WHERE id = ?', [r.insertId]).catch(() => {});
					if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, '角色重复分配');
					if (e.code === 'ER_NO_REFERENCED_ROW_2') throw new ApiError(400, `角色 ${id} 不存在`);
					throw e;
				}
			}
			return r.insertId;
		};
		if (!ownTx) return run(db);
		const conn = db === pool ? await pool.getConnection() : db;
		try {
			await conn.beginTransaction();
			const id = await run(conn);
			await conn.commit();
			return id;
		} catch (e) {
			await conn.rollback().catch(() => {});
			throw e;
		} finally {
			if (conn !== db) conn.release();
		}
	}
	// 与 Rust 后端一致：返回完整用户对象（含角色编码与审计字段）
	async function userOut(id) {
		const [u] = await pool.query(
			`SELECT id, username, display_name, role, created_by, updated_by,
			 DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
			 DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
			 FROM users WHERE id = ?`, [id]);
		if (!u.length) throw new ApiError(404, '用户不存在');
		u[0].roles = await userRoleCodes(id);
		return u[0];
	}
	if (p === '/api/users' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:permission:create');
		// 与 Rust 后端一致：用户名非空、长度上限（码点）、密码 6–72 位、显示名长度上限
		const username = expectStrReq(body.username, '用户名').trim();
		if (!username) throw new ApiError(400, '用户名不能为空');
		if ([...username].length > USERNAME_MAX) throw new ApiError(400, `用户名最长 ${USERNAME_MAX} 位`);
		// 与 Rust serde 一致：password 为 String，非字符串拒绝 422
		if (typeof body.password !== 'string') throw new ApiError(422, '密码格式不正确');
		checkPasswordLen(body.password);
		const display = expectStrOpt(body.display_name, '显示名').trim();
		if ([...display].length > DISPLAY_NAME_MAX) throw new ApiError(400, `显示名最长 ${DISPLAY_NAME_MAX} 位`);
		const [dup] = await pool.query('SELECT id FROM users WHERE username = ?', [username]);
		if (dup.length) throw new ApiError(400, `用户名 ${username} 已存在`);
		// 与 Rust/import 口径统一：仅角色集含 admin（ci）才持全局管理员锁——
		// 创建非 admin 用户不改变管理员数量，无需与删除/改角色串行化。
		// 非数组/空 role_ids 不查库直接免锁（mysql2 对空数组会展开成语法错误的 IN ()）
		const roleIds = Array.isArray(body.role_ids) ? body.role_ids : [];
		const [roleRows] = roleIds.length
			? await pool.query('SELECT code FROM roles WHERE id IN (?)', [roleIds])
			: [[]];
		const needAdminLock = roleRows.some((r) => String(r.code).toLowerCase() === 'admin');
		const id = needAdminLock
			? await withAdminLock((conn) => createUser({ ...body, username, display_name: display }, conn, auth.username))
			: await createUser({ ...body, username, display_name: display }, pool, auth.username);
		return send(res, 200, await userOut(id));
	}
	if (p === '/api/users/import' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:permission:import');
		// 与 Rust 后端一致：items 必填且为数组（缺失时 400，不再静默当空导入）
		if (!Array.isArray(body.items)) throw new ApiError(400, 'items 必填且必须为数组');
		const items = body.items;
		// 与 Rust serde Vec<UserImportItem> 一致：行内 username 非字符串整单 422（不再强转放行）
		items.forEach((it) => expectStrReq(it && it.username, '用户名'));
		let created = 0;
		const failed = [];
		// 与 Rust 后端一致：cols 不回显明文密码（密码列置空）
		// 回显与 Rust 一致：display_name/role 同样 trim 后回显（失败行导出列口径对齐）
		const colsOf = (it) => [String(it.username ?? '').trim(), '', String(it.display_name ?? '').trim(), String(it.role ?? '').trim()];
		// 整体事务：任一行 SQL 出错则全部回滚，避免半截导入
		const runImport = async (conn) => {
			await conn.beginTransaction();
			try {
				for (let i = 0; i < items.length; i++) {
					const it = items[i];
					const username = String(it.username ?? '').trim();
					const display = String(it.display_name ?? '').trim();
					// 与 Rust 后端一致：用户名必填/长度上限（码点）、密码 6–72 位、显示名长度上限
					if (!username) {
						failed.push({ row: i + 1, cols: colsOf(it), reason: '用户名（必填）未填写' });
						continue;
					}
					if ([...username].length > USERNAME_MAX) {
						failed.push({ row: i + 1, cols: colsOf(it), reason: `用户名最长 ${USERNAME_MAX} 位` });
						continue;
					}
					if ([...display].length > DISPLAY_NAME_MAX) {
						failed.push({ row: i + 1, cols: colsOf(it), reason: `显示名最长 ${DISPLAY_NAME_MAX} 位` });
						continue;
					}
					const pw = String(it.password ?? '');
					// 与 Rust 后端一致：check_password_len 口径——原始串字符数（码点）6–72，不 trim
					if ([...pw].length < 6 || [...pw].length > 72) {
						failed.push({ row: i + 1, cols: colsOf(it), reason: '密码长度须在 6–72 位之间' });
						continue;
					}
					const [dup] = await conn.query('SELECT id FROM users WHERE username = ?', [username]);
					if (dup.length) {
						failed.push({ row: i + 1, cols: colsOf(it), reason: '用户名已存在' });
						continue;
					}
					// 与 Rust 后端一致：角色编码不存在时该行失败，而非静默建用户。
					// ownTx=false：行写入并入外层导入事务，补偿逻辑仍在 createUser 内生效
					try {
						await createUser({ ...it, username, display_name: display }, conn, auth.username, false);
					} catch (e) {
						if (e instanceof ApiError && e.status === 400) {
							failed.push({ row: i + 1, cols: colsOf(it), reason: e.message });
							continue;
						}
						// 与 Rust 后端一致：并发插入撞唯一键/角色被并发删除，
						// 按行失败而非整单回滚（语句级错误不会回滚整个事务）
						if (e.code === 'ER_DUP_ENTRY') {
							failed.push({ row: i + 1, cols: colsOf(it), reason: '用户名已存在' });
							continue;
						}
						if (e.code === 'ER_NO_REFERENCED_ROW_2') {
							failed.push({ row: i + 1, cols: colsOf(it), reason: `角色「${it.role ?? ''}」不存在` });
							continue;
						}
						throw e;
					}
					created++;
				}
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			}
		};
		// 与 Rust 后端一致：导入可能分配 admin 角色时持全局管理员锁。
		// 删除单方面兼容后导入仅认 role 字符串（与 Rust UserImportItem 接受面一致），只判 role；
		// 大小写不敏感：角色查找走 ci，"ADMIN"/"Admin" 同样绑定 admin 角色并须取锁
		const hasAdminRow = items.some((it) => String(it.role ?? '').trim().toLowerCase() === 'admin');
		if (hasAdminRow) {
			await withAdminLock(runImport);
		} else {
			const conn = await pool.getConnection();
			try {
				await runImport(conn);
			} finally {
				conn.release();
			}
		}
		await audit(auth.username, 'user.import', '', `共 ${items.length} 行，成功 ${created} 行，失败 ${failed.length} 行`);
		return send(res, 200, { total: items.length, created, failed });
	}
	mm = p.match(/^\/api\/users\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:permission:update');
			const [tgt] = await pool.query('SELECT username FROM users WHERE id = ?', [id]);
			if (!tgt.length) throw new ApiError(404, '用户不存在');
			const tgtName = tgt[0].username;
			// 与 Rust serde Option 一致：null 视为缺省（不变更该字段）。
			// 否则 String(null) 会把显示名静默写成 "null" 落库，role_ids:null/password:null 误报 400
			if (body.password === null) delete body.password;
			if (body.display_name === null) delete body.display_name;
			if (body.role_ids === null) delete body.role_ids;
			// 与 Rust 后端一致：先做全部输入校验，再进入事务写入
			if (body.password !== undefined) {
				checkPasswordLen(body.password);
			}
			// 与 Rust 后端一致：先 trim 再校验并绑定落库（校验用 trim 值、绑定原始值会形成口径分叉）
			const displayName = body.display_name === undefined ? undefined : expectStrOpt(body.display_name, '显示名').trim();
			if (displayName !== undefined && [...displayName].length > DISPLAY_NAME_MAX) {
				throw new ApiError(400, `显示名最长 ${DISPLAY_NAME_MAX} 位`);
			}
			let newCodes = [];
			const seen = new Set();
			if (body.role_ids !== undefined) {
				if (!Array.isArray(body.role_ids)) throw new ApiError(400, 'role_ids 必须为数组');
				for (const rid of body.role_ids) {
					if (seen.has(rid)) continue;
					seen.add(rid);
					const [rr] = await pool.query('SELECT id, code FROM roles WHERE id = ?', [rid]);
					if (!rr[0]) throw new ApiError(400, `角色 ${rid} 不存在`);
					newCodes.push(rr[0].code);
				}
			}
			// 与 Rust 后端一致：全部变更在同一事务内提交；
			// 角色绑定变更时持全局管理员锁，"防零管理员"检查与写入串行化
			const doUpdate = async (conn) => {
				await conn.beginTransaction();
				try {
					if (body.role_ids !== undefined) {
						// 防止移除最后一个管理员（自己的场景单独提示）
						const [hadAdmin] = await conn.query(
							"SELECT ur.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ? AND r.code = 'admin'", [id]);
						if (hadAdmin.length && !newCodes.some((c) => String(c).toLowerCase() === 'admin')) {
							if (id === auth.id) throw new ApiError(400, '不能取消自己的管理员角色');
							const [others] = await conn.query(
								"SELECT ur.user_id FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE r.code = 'admin' AND ur.user_id <> ? LIMIT 1", [id]);
							if (!others.length) throw new ApiError(400, '系统必须至少保留一名管理员');
						}
						await conn.query('DELETE FROM user_roles WHERE user_id = ?', [id]);
						for (const rid of [...seen]) {
							try {
								await conn.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [id, rid]);
							} catch (e) {
								// 与 Rust 后端一致：角色在校验后被并发删除/重复绑定，映射 400 而非 FK 500
								if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, '角色重复分配');
								if (e.code === 'ER_NO_REFERENCED_ROW_2') throw new ApiError(400, `角色 ${rid} 不存在`);
								throw e;
							}
						}
						await conn.query('UPDATE users SET role = ? WHERE id = ?', [newCodes.some((c) => String(c).toLowerCase() === 'admin') ? 'admin' : 'operator', id]);
					}
					if (displayName !== undefined) await conn.query('UPDATE users SET display_name = ? WHERE id = ?', [displayName, id]);
					// token_version +1：该用户此前签发的所有 JWT 立即失效，需重新登录（与 Rust 一致）
					if (body.password !== undefined) {
						// 与 Rust 后端一致：password 非字符串拒绝 422（serde String 口径）
						if (typeof body.password !== 'string') throw new ApiError(422, '密码格式不正确');
						await conn.query('UPDATE users SET password_hash = ?, token_version = token_version + 1 WHERE id = ?', [await bcrypt.hash(body.password, 10), id]);
					}
					await conn.query('UPDATE users SET updated_by = ? WHERE id = ?', [auth.username, id]);
					await conn.commit();
				} catch (e) {
					await conn.rollback();
					throw e;
				}
			};
			if (body.role_ids !== undefined) {
				await withAdminLock(doUpdate);
			} else {
				const conn = await pool.getConnection();
				try {
					await doUpdate(conn);
				} finally {
					conn.release();
				}
			}
			if (body.password !== undefined) {
				await audit(auth.username, 'user.password', tgtName, '修改了用户密码，旧登录态已失效');
			}
			return send(res, 200, await userOut(id));
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:permission:delete');
			if (id === auth.id) throw new ApiError(400, '不能删除自己');
			const [tgt] = await pool.query('SELECT username FROM users WHERE id = ?', [id]);
			// 与 Rust 后端一致：用户不存在返回 404
			if (!tgt.length) throw new ApiError(404, `用户 ${id} 不存在`);
			// 与 Rust 后端一致：无条件持全局管理员锁（"是否管理员"判定与删除
			// 都在锁内完成，防止锁外过期判定绕过防护），且删除在同一事务内、
			// rows_affected=0 时 404（并发下已被他人删除）
			await withAdminLock(async (conn) => {
				const [isAdmin] = await conn.query(
					"SELECT ur.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ? AND r.code = 'admin'", [id]);
				if (isAdmin.length) {
					const [others] = await conn.query(
						"SELECT ur.user_id FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE r.code = 'admin' AND ur.user_id <> ? LIMIT 1", [id]);
					if (!others.length) throw new ApiError(400, '系统必须至少保留一名管理员');
				}
				await conn.beginTransaction();
				try {
					await conn.query('DELETE FROM user_roles WHERE user_id = ?', [id]);
					const [del] = await conn.query('DELETE FROM users WHERE id = ?', [id]);
					if (!del.affectedRows) throw new ApiError(404, `用户 ${id} 不存在`);
					await conn.commit();
				} catch (e) {
					await conn.rollback();
					throw e;
				}
			});
			await audit(auth.username, 'user.delete', tgt[0].username, `删除了用户 #${id}`);
			return send(res, 204);
		}
	}

	// ---- 角色 / 权限（权限码与 Rust 后端一致：menu:permission:roles / btn:permission:*） ----
	if (p === '/api/permissions') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:permission:roles');
		const [rows] = await pool.query('SELECT id, code, type, name, parent_code, sort_order FROM permissions ORDER BY sort_order, id');
		return send(res, 200, rows);
	}
	// 与 Rust 后端一致：返回完整角色对象（含审计字段与时间）
	async function roleOut(id) {
		const [rows] = await pool.query(
			`SELECT id, code, name, remark, is_system, created_by, updated_by,
			 DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
			 DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
			 FROM roles WHERE id = ?`, [id]);
		return rows[0];
	}
	if (p === '/api/roles' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:permission:roles');
		// 与 Rust 后端一致：列表含审计字段与时间
		const [rows] = await pool.query(
			`SELECT id, code, name, remark, is_system, created_by, updated_by,
			 DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%s') AS created_at,
			 DATE_FORMAT(updated_at, '%Y-%m-%dT%H:%i:%s') AS updated_at
			 FROM roles ORDER BY id`);
		return send(res, 200, rows);
	}
	if (p === '/api/roles' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:permission:create');
		// 与 Rust 一致：编码与名称合并校验文案（原拆两条与 Rust 分叉）
		const code = expectStrReq(body.code, '角色编码').trim();
		if (typeof body.name !== 'string') throw new ApiError(422, '角色名称格式不正确');
		const name = body.name.trim();
		if (!code || !name) throw new ApiError(400, '编码和名称不能为空');
		// 与 Rust 后端一致：roles.code/name VARCHAR(64)、remark VARCHAR(255)，超长先 400 而非 1406→500
		if ([...code].length > 64) throw new ApiError(400, '编码最长 64 位');
		if ([...name].length > 64) throw new ApiError(400, '名称最长 64 位');
		const remark = body.remark === undefined || body.remark === null ? '' : String(body.remark);
		if ([...remark].length > 255) throw new ApiError(400, '备注最长 255 位');
		const [dup] = await pool.query('SELECT id FROM roles WHERE code = ?', [code]);
		if (dup.length) throw new ApiError(400, `角色编码 ${code} 已存在`);
		let id;
		try {
			const [r] = await pool.query('INSERT INTO roles (code, name, remark, is_system, created_by, updated_by) VALUES (?, ?, ?, 0, ?, ?)', [code, name, remark, auth.username, auth.username]);
			id = r.insertId;
		} catch (e) {
			// 与 Rust 后端一致：并发下 code 唯一键冲突兜底为 400
			if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `角色编码 ${code} 已存在`);
			throw e;
		}
		return send(res, 200, await roleOut(id));
	}
	mm = p.match(/^\/api\/roles\/(\d+)\/permissions$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		if (m === 'GET') {
			await requirePerm(auth, 'menu:permission:roles');
			// 与 Rust 后端一致：全量权限的三态映射（未配置的为 none）
			const [rows] = await pool.query(
				'SELECT p.code, rp.state FROM permissions p LEFT JOIN role_permissions rp ON rp.permission_id = p.id AND rp.role_id = ? ORDER BY p.sort_order, p.id',
				[id]
			);
			const states = {};
			for (const r of rows) states[r.code] = r.state || 'none';
			return send(res, 200, states);
		}
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:permission:update');
			// 与 Rust 后端一致：admin 角色拥有全部权限，不可配置
			const [rr] = await pool.query('SELECT code FROM roles WHERE id = ?', [id]);
			if (!rr.length) throw new ApiError(404, '角色不存在');
			if (String(rr[0].code).toLowerCase() === 'admin') throw new ApiError(403, 'admin 角色拥有全部权限，无需配置');
			// 与 Rust 后端一致：states 必填（Rust 缺失反序列化失败 4xx）；
			// 若缺省当 {} 处理会静默清空该角色全部权限并 200，属破坏性分叉
			if (!body.states || typeof body.states !== 'object' || Array.isArray(body.states)) {
				throw new ApiError(400, 'states 必填且必须为对象');
			}
			const states = body.states;
			// 与 Rust 后端一致：校验状态值与权限编码，非法则 400
			const [allPerms] = await pool.query('SELECT code FROM permissions');
			const validCodes = new Set(allPerms.map((r) => r.code));
			for (const [code, state] of Object.entries(states)) {
				// 校验顺序与 Rust 一致：先编码后状态值——双非法条目时报错才能一致；
				// 文案与 Rust 一致（无冒号）
				if (!validCodes.has(code)) throw new ApiError(400, `未知权限编码 ${code}`);
				if (!['allow', 'deny', 'none'].includes(state)) throw new ApiError(400, `非法权限状态 ${state}`);
			}
			// 与 Rust 后端一致：清空重写在同一事务内，中途失败回滚保持原状
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				await conn.query('DELETE FROM role_permissions WHERE role_id = ?', [id]);
				for (const [code, state] of Object.entries(states)) {
					if (!state || state === 'none') continue;
					const [pr] = await conn.query('SELECT id FROM permissions WHERE code = ?', [code]);
					if (!pr.length) continue;
					try {
						await conn.query('INSERT INTO role_permissions (role_id, permission_id, state) VALUES (?, ?, ?)', [id, pr[0].id, state]);
					} catch (e) {
						// 与 Rust 一致：角色在并发窗口被删除触发外键 1452 → 400 而非 500
						if (e.errno === 1452 || e.code === 'ER_NO_REFERENCED_ROW_2') {
							throw new ApiError(400, '角色不存在或已被删除');
						}
						throw e;
					}
				}
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			return send(res, 200, states);
		}
	}
	mm = p.match(/^\/api\/roles\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		const [rows] = await pool.query('SELECT is_system FROM roles WHERE id = ?', [id]);
		if (!rows.length) throw new ApiError(404, '角色不存在');
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:permission:update');
			// 与 Rust 后端一致：系统内置角色 403
			if (rows[0].is_system) throw new ApiError(403, '系统内置角色不可修改');
			const name = expectStrReq(body.name, '角色名称').trim();
			if (!name) throw new ApiError(400, '名称不能为空');
			// 与 Rust 后端一致：roles.name VARCHAR(64)、remark VARCHAR(255)，超长先 400 而非 1406→500
			if ([...name].length > 64) throw new ApiError(400, '名称最长 64 位');
			const remark = body.remark === undefined || body.remark === null ? '' : String(body.remark);
			if ([...remark].length > 255) throw new ApiError(400, '备注最长 255 位');
			await pool.query('UPDATE roles SET name = ?, remark = ?, updated_by = ? WHERE id = ?', [name, remark, auth.username, id]);
			return send(res, 200, await roleOut(id));
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:permission:delete');
			// 与 Rust 后端一致：系统内置角色 403
			if (rows[0].is_system) throw new ApiError(403, '系统内置角色不可删除');
			// 与 Rust 一致：角色读取、占用检查与删除单事务原子化，
			// 防止"检查通过→并发分配用户→删除"竞态留下悬空 user_roles
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				const [used] = await conn.query('SELECT id FROM user_roles WHERE role_id = ? LIMIT 1 FOR UPDATE', [id]);
				if (used.length) {
					await conn.rollback();
					throw new ApiError(400, '该角色已分配给用户，请先解除分配');
				}
				await conn.query('DELETE FROM role_permissions WHERE role_id = ?', [id]);
				await conn.query('DELETE FROM roles WHERE id = ?', [id]);
				await conn.commit();
			} catch (e) {
				await conn.rollback().catch(() => {});
				throw e;
			} finally {
				conn.release();
			}
			return send(res, 204);
		}
	}

	throw new ApiError(404, '未实现');
}

const server = http.createServer(async (req, res) => {
	if (req.method === 'OPTIONS') return send(res, 204);
	const url = new URL(req.url, 'http://localhost');
	try {
		// 与 Rust 一致：导入路由放宽到 10MB，其余 2MB；超限 413
		const limit = url.pathname.includes('/import') ? BODY_MAX_IMPORT : BODY_MAX;
		const body = await readBody(req, limit);
		await handle(req, res, url, body);
	} catch (e) {
		if (e instanceof ApiError) {
			// 与 axum 未知路由一致：404 返回空体（不带 error JSON）
			if (e.status === 404 && String(e.message).startsWith('未实现')) return send(res, 404);
			return send(res, e.status, { error: e.message });
		}
		// 与 Rust error.rs 一致：500 不回显内部错误细节（表名/SQL 片段只进日志），
		// 文案统一「数据库操作失败」
		console.error('[api]', e);
		send(res, 500, { error: '数据库操作失败' });
	}
});

pool
	.query('SELECT 1')
	.then(() => console.log('[api] MySQL connected'))
	.catch((e) => console.error('[api] MySQL connect failed:', e.message));

server.listen(PORT, () => console.log(`[api] listening on :${PORT}`));
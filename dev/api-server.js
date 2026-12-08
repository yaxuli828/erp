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
		if (sig !== parts[2]) return null;
		const claims = JSON.parse(Buffer.from(parts[1], 'base64url').toString());
		if (claims.exp && claims.exp < Math.floor(Date.now() / 1000)) return null;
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

// 限速 key 归一化：MySQL utf8mb4_unicode_ci 大小写不敏感且忽略尾随空格，
// "Admin"/"admin " 与 "admin" 是同一用户——key 必须同样归一，否则限速可被绕过
function normLoginKey(username) {
	return String(username ?? '').trim().toLowerCase();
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
	const e = loginFails.get(key);
	if (!e || now - e.first > LOGIN_FAIL_WINDOW_MS) {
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

function readBody(req) {
	return new Promise((resolve) => {
		let raw = '';
		req.on('data', (c) => (raw += c));
		req.on('end', () => {
			try {
				resolve(raw ? JSON.parse(raw) : {});
			} catch {
				resolve({});
			}
		});
	});
}

// ---------- 列表分页（与 Rust 后端语义一致） ----------
const MAX_PAGE_SIZE = 500;

// 传 page_size 时返回分页；未传时返回 null（保持全量数组旧行为）
function parsePaging(url) {
	// 与 Rust 后端一致：不传 page_size 返回全量（兼容旧行为）；
	// 传了但非法 → 400，不再静默退化为全表查询
	const raw = url.searchParams.get('page_size');
	if (raw === null) return null;
	const ps = Number(raw);
	if (!Number.isInteger(ps) || ps <= 0) throw new ApiError(400, 'page_size 必须为正整数');
	const pageRaw = Number(url.searchParams.get('page') || 1);
	let page = Math.max(1, Number.isFinite(pageRaw) ? Math.floor(pageRaw) : 1);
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
	const is_admin = roles.includes('admin');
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
	return { id: claims.sub, username: claims.username, is_admin: claims.role === 'admin', tv: claims.tv ?? 0 };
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

// ---------- 路由 ----------
async function handle(req, res, url, body) {
	const p = url.pathname;
	const m = req.method;

	if (p === '/api/health') return send(res, 200, { status: 'ok', database: 'up' });

	// ---- 鉴权 ----
	if (p === '/api/auth/bootstrap') {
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
			const username = String(rawUsername ?? '').trim();
			if (!username) throw new ApiError(400, '用户名不能为空');
			// 与 Rust 后端一致：密码至少 6 位
			if (!password || String(password).length < 6) throw new ApiError(400, '密码至少 6 位');
			const hash = bcrypt.hashSync(password, 10);
			let r;
			try {
				[r] = await lockConn.query(
					"INSERT INTO users (username, password_hash, display_name, role) VALUES (?, ?, ?, 'admin')",
					[username, hash, String(display_name ?? '').trim()]
				);
			} catch (e) {
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(403, '系统已存在用户，无法重复初始化');
				throw e;
			}
			const [roles] = await lockConn.query("SELECT id FROM roles WHERE code = 'admin'");
			if (roles[0]) await lockConn.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [r.insertId, roles[0].id]);
			// 与 Rust 后端一致：返回 token + user 对象
			const user = await loadUserInfo(r.insertId);
			return send(res, 200, { token: issueToken(r.insertId, username, 'admin', 0), user });
		} finally {
			await lockConn.query("SELECT RELEASE_LOCK('erp_bootstrap_register')").catch(() => {});
			lockConn.release();
		}
	}
	if (p === '/api/auth/login' && m === 'POST') {
		const uname = String(body.username ?? '').trim();
		// 与 Rust 后端一致：用户名/密码为空直接 400
		if (!uname || !body.password) throw new ApiError(400, '用户名和密码不能为空');
		if (loginBlocked(uname)) throw new ApiError(429, '登录失败次数过多，请 15 分钟后再试');
		const [rows] = await pool.query('SELECT id, username, password_hash, role, token_version FROM users WHERE username = ?', [uname]);
		const user = rows[0];
		if (!user || !bcrypt.compareSync(body.password || '', user.password_hash)) {
			loginRecordFail(uname);
			throw new ApiError(401, '用户名或密码错误');
		}
		loginClear(uname);
		// 与 Rust 后端一致：返回 token + user 对象
		const info = await loadUserInfo(user.id);
		return send(res, 200, { token: issueToken(user.id, user.username, user.role, user.token_version), user: info });
	}
	if (p === '/api/auth/me') {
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
		let sql = 'SELECT * FROM units WHERE 1 = 1';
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
		const uname = String(name ?? '').trim();
		if (!uname) throw new ApiError(400, '名称不能为空');
		const [dup] = await pool.query('SELECT id FROM units WHERE name = ?', [uname]);
		if (dup.length) throw new ApiError(400, `单位「${uname}」已经有了，换个名字吧`);
		try {
			await pool.query(
				"INSERT INTO units (name, unit_type, source, alias, created_by, updated_by) VALUES (?, 'count', 'custom', ?, ?, ?)",
				[uname, alias || '', auth.username, auth.username]
			);
		} catch (e) {
			// 并发下唯一键冲突兜底为 400
			if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `单位「${uname}」已经有了，换个名字吧`);
			throw e;
		}
		const [rows] = await pool.query('SELECT * FROM units WHERE name = ?', [uname]);
		return send(res, 200, rows[0]);
	}
	if (p === '/api/units/import' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:units:import');
		const items = body.items || [];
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
				const alias = String(it.alias ?? '').trim();
				if (!name) {
					failed.push({ row: i + 1, cols: [it.name, it.alias || ''], reason: '名称（必填）未填写' });
					continue;
				}
				if (name.length > 64) {
					failed.push({ row: i + 1, cols: [name, alias], reason: '名称最长 64 位' });
					continue;
				}
				if (alias.length > 255) {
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
		// 与 Rust 后端一致：校验登录态（改过密码的旧令牌不得再调用）
		const auth = await getAuth(req);
		await checkTokenVersion(auth);
		const fromName = url.searchParams.get('from');
		const toName = url.searchParams.get('to');
		const [from] = await pool.query('SELECT base_rate FROM units WHERE name = ?', [fromName]);
		const [to] = await pool.query('SELECT base_rate FROM units WHERE name = ?', [toName]);
		if (!from.length) throw new ApiError(404, `单位 ${fromName} 不存在`);
		if (!to.length) throw new ApiError(404, `单位 ${toName} 不存在`);
		if (from[0].base_rate == null || to[0].base_rate == null) throw new ApiError(400, '仅计重单位之间可以转换');
		// 与 Rust 后端一致：qty 缺省 1，结果四舍五入 6 位小数
		const qtyRaw = url.searchParams.get('qty');
		const qty = qtyRaw === null || qtyRaw === '' ? 1 : Number(qtyRaw);
		const result = Math.round(((qty * from[0].base_rate) / to[0].base_rate) * 1e6) / 1e6;
		return send(res, 200, { from: fromName, to: toName, qty, result });
	}
	let mm = p.match(/^\/api\/units\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		const [rows] = await pool.query('SELECT source, name FROM units WHERE id = ?', [id]);
		if (!rows.length) throw new ApiError(404, '单位不存在');
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:units:update');
			// 与 Rust 后端一致：系统内置单位 403
			if (rows[0].source === 'system') throw new ApiError(403, '系统内置单位不可修改');
			const uname = String(body.name ?? '').trim();
			if (!uname) throw new ApiError(400, '名称不能为空');
			if (uname.length > 64) throw new ApiError(400, '名称最长 64 位');
			const [dup] = await pool.query('SELECT id FROM units WHERE name = ? AND id <> ?', [uname, id]);
			if (dup.length) throw new ApiError(400, `单位「${uname}」已经有了，换个名字吧`);
			// 与 Rust 后端一致：商品按名称引用单位，在用单位禁止改名（避免引用悬空）
			if (uname !== rows[0].name) {
				const [used] = await pool.query('SELECT id FROM products WHERE unit = ? LIMIT 1', [rows[0].name]);
				if (used.length) throw new ApiError(400, `单位「${rows[0].name}」已被商品使用，不可改名；请先调整相关商品的单位`);
			}
			try {
				await pool.query('UPDATE units SET name = ?, alias = ?, updated_by = ? WHERE id = ?', [uname, String(body.alias ?? '').trim(), auth.username, id]);
			} catch (e) {
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `单位「${uname}」已经有了，换个名字吧`);
				throw e;
			}
			const [u] = await pool.query('SELECT * FROM units WHERE id = ?', [id]);
			return send(res, 200, u[0]);
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:units:delete');
			// 与 Rust 后端一致：系统内置单位 403
			if (rows[0].source === 'system') throw new ApiError(403, '系统内置单位不可删除');
			const [used] = await pool.query('SELECT id FROM products WHERE unit = ? LIMIT 1', [rows[0].name]);
			if (used.length) throw new ApiError(400, `单位「${rows[0].name}」已被商品使用，不可删除`);
			await pool.query('DELETE FROM units WHERE id = ?', [id]);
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
		const name = String(body.name ?? '').trim();
		if (!name) throw new ApiError(400, '分类名称不能为空');
		let parent = null;
		if (body.parent_id) {
			parent = (await pool.query('SELECT id, level FROM categories WHERE id = ?', [body.parent_id]))[0][0];
			// 与 Rust 后端一致：上级不存在返回 404
			if (!parent) throw new ApiError(404, '上级分类不存在');
		}
		const level = parent ? parent.level + 1 : 1;
		if (level > 3) throw new ApiError(400, '最多三级分类');
		const [dup] = await pool.query('SELECT id FROM categories WHERE name = ? AND parent_id <=> ?', [name, parent ? parent.id : null]);
		if (dup.length) throw new ApiError(400, `同级下已有「${name}」，换个名字吧`);
		let r;
		try {
			[r] = await pool.query('INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)', [name, level, parent ? parent.id : null, auth.username, auth.username]);
		} catch (e) {
			// 同级同名唯一键兜底：并发竞态时映射为 400
			if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `同级下已有「${name}」，换个名字吧`);
			throw e;
		}
		return send(res, 200, { id: r.insertId, name, level, parent_id: parent ? parent.id : null });
	}
	if (p === '/api/categories/import' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:categories:import');
		const items = body.items || [];
		// 与 Rust 后端一致：字段为 parent；名称索引支持后续行引用本文件新建的上级
		const [all] = await pool.query('SELECT id, name, level, parent_id FROM categories');
		const by_name = new Map();
		for (const r of all) {
			if (!by_name.has(r.name)) by_name.set(r.name, []);
			by_name.get(r.name).push(r);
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
				const parent = String(it.parent ?? it.parent_name ?? '').trim();
				const cols = [name, parent];
				if (!name) {
					failed.push({ row: i + 1, cols, reason: '名称（必填）未填写' });
					continue;
				}
				let parent_id = null;
				let level = 1;
				if (parent) {
					const v = by_name.get(parent) || [];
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
				const key = name + '|' + parent_id;
				if (seen.has(key)) {
					failed.push({ row: i + 1, cols, reason: '文件内同级名称重复' });
					continue;
				}
				seen.add(key);
				if (all.some((r) => r.name === name && r.parent_id === parent_id)) {
					failed.push({ row: i + 1, cols, reason: '同级下已存在同名分类' });
					continue;
				}
				let r;
				try {
					[r] = await conn.query('INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)', [name, level, parent_id, auth.username, auth.username]);
				} catch (e) {
					// 同级同名唯一键兜底：并发竞态冲突按行记录失败，不影响其余行（与 Rust 后端一致）
					if (e.code === 'ER_DUP_ENTRY') {
						failed.push({ row: i + 1, cols, reason: '同级下已存在同名分类' });
						continue;
					}
					throw e;
				}
				if (!by_name.has(name)) by_name.set(name, []);
				by_name.get(name).push({ id: r.insertId, name, level, parent_id });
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
			const name = String(body.name ?? '').trim();
			if (!name) throw new ApiError(400, '分类名称不能为空');
			const [row] = await pool.query('SELECT parent_id FROM categories WHERE id = ?', [id]);
			if (!row.length) throw new ApiError(404, '分类不存在');
			const [dup] = await pool.query('SELECT id FROM categories WHERE name = ? AND parent_id <=> ? AND id <> ?', [name, row[0].parent_id, id]);
			if (dup.length) throw new ApiError(400, `同级下已有「${name}」，换个名字吧`);
			try {
				await pool.query('UPDATE categories SET name = ?, updated_by = ? WHERE id = ?', [name, auth.username, id]);
			} catch (e) {
				// 同级同名唯一键兜底：并发竞态时映射为 400
				if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `同级下已有「${name}」，换个名字吧`);
				throw e;
			}
			return send(res, 200, { id });
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:categories:delete');
			// 与 Rust 后端一致：分类不存在返回 404
			const [self] = await pool.query('SELECT id FROM categories WHERE id = ?', [id]);
			if (!self.length) throw new ApiError(404, '分类不存在');
			const [kids] = await pool.query('SELECT id FROM categories WHERE parent_id = ?', [id]);
			if (kids.length) throw new ApiError(400, '该分类下还有子分类，请先删除子分类');
			// 与 Rust 后端一致：分类被商品引用时禁止删除
			const [used] = await pool.query('SELECT id FROM products WHERE category_id = ? LIMIT 1', [id]);
			if (used.length) throw new ApiError(400, '该分类下还有商品，不可删除');
			await pool.query('DELETE FROM categories WHERE id = ?', [id]);
			return send(res, 204);
		}
	}

	// ---- 商品 ----
	const PROD_SELECT = `SELECT p.id, p.code, p.name, p.category_id, c.name AS category_name, p.product_type,
		p.unit, p.spec,
		(SELECT pb.barcode FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.is_primary = 1 LIMIT 1) AS barcode,
		(SELECT COUNT(*) FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.is_primary = 0) AS extra_count,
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

	if (p === '/api/products' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:maintenance');
		const cid = url.searchParams.get('category_id');
		const q = String(url.searchParams.get('q') || '').trim();
		let sql = PROD_SELECT + ' WHERE 1 = 1';
		const args = [];
		if (cid) {
			sql += ' AND p.category_id = ?';
			args.push(cid);
		}
		if (q) {
			sql += ' AND (p.name LIKE ? OR p.spec LIKE ? OR EXISTS (SELECT 1 FROM product_barcodes pb WHERE pb.product_id = p.id AND pb.barcode LIKE ?))';
			args.push(`%${q}%`, `%${q}%`, `%${q}%`);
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
		const name = String(body.name ?? '').trim();
		if (!name) throw new ApiError(400, '商品名称不能为空');
		const cid = Number(body.category_id);
		if (!cid) throw new ApiError(400, '请选择分类');
		const [cat] = await pool.query('SELECT id FROM categories WHERE id = ?', [cid]);
		// 与 Rust 后端一致：分类不存在返回 404
		if (!cat.length) throw new ApiError(404, '分类不存在');
		const [dup] = await pool.query('SELECT id FROM products WHERE name = ? AND category_id = ?', [name, cid]);
		if (dup.length) throw new ApiError(400, `该分类下已存在同名商品「${name}」`);
		const unit = String(body.unit ?? '').trim();
		if (!unit) throw new ApiError(400, '基本单位不能为空');
		{
			const [u] = await pool.query('SELECT unit_type FROM units WHERE name = ?', [unit]);
			if (!u.length) throw new ApiError(400, `单位「${unit}」不存在，请先在单位维护中添加`);
			const want = type === 'weight' ? 'weight' : 'count';
			if (u[0].unit_type !== want) {
				throw new ApiError(400, `单位「${unit}」是${u[0].unit_type === 'weight' ? '计重' : '计数'}单位，与商品类型不匹配`);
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
		// 与 Rust 后端一致：商品与条码在同一事务写入；条码唯一键冲突(ER_DUP_ENTRY)映射为 400
		const conn = await pool.getConnection();
		let insertId;
		try {
			await conn.beginTransaction();
			const [ins] = await conn.query(
				'INSERT INTO products (code, name, category_id, product_type, unit, spec, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
				[code, name, cid, type, unit, String(body.spec ?? '').trim(), auth.username, auth.username]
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
			return send(res, 200, { ...rows[0], barcodes: pbs.map((x) => x.barcode) });
		}
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:maintenance:update');
			const [rows] = await pool.query('SELECT product_type FROM products WHERE id = ?', [id]);
			if (!rows.length) throw new ApiError(404, '商品不存在');
			const type = rows[0].product_type;
			const name = String(body.name ?? '').trim();
			if (!name) throw new ApiError(400, '商品名称不能为空');
			const cid = Number(body.category_id);
			if (!cid) throw new ApiError(400, '请选择分类');
			const [cat] = await pool.query('SELECT id FROM categories WHERE id = ?', [cid]);
			// 与 Rust 后端一致：分类不存在返回 404
			if (!cat.length) throw new ApiError(404, '分类不存在');
			const [dup] = await pool.query('SELECT id FROM products WHERE name = ? AND category_id = ? AND id <> ?', [name, cid, id]);
			if (dup.length) throw new ApiError(400, `该分类下已存在同名商品「${name}」`);
			const unit = String(body.unit ?? '').trim();
			if (!unit) throw new ApiError(400, '基本单位不能为空');
			{
				const [u] = await pool.query('SELECT unit_type FROM units WHERE name = ?', [unit]);
				if (!u.length) throw new ApiError(400, `单位「${unit}」不存在，请先在单位维护中添加`);
				if (u[0].unit_type !== (type === 'weight' ? 'weight' : 'count')) {
					throw new ApiError(400, `单位「${unit}」与商品类型不匹配`);
				}
			}
			const bcList = normalizeBarcodes(body.barcode, body.barcodes);
			await checkBarcodesUnique(bcList, id);
			// 与 Rust 后端一致：商品更新与条码重写在同一事务；条码唯一键冲突映射为 400
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				await conn.query(
					'UPDATE products SET name = ?, category_id = ?, unit = ?, spec = ?, updated_by = ? WHERE id = ?',
					[name, cid, unit, String(body.spec ?? '').trim(), auth.username, id]
				).catch((e) => {
					// 同分类同名唯一键兜底：并发竞态时映射为 400
					if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `该分类下已存在同名商品「${name}」`);
					throw e;
				});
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
			await pool.query('DELETE FROM product_barcodes WHERE product_id = ?', [id]);
			await pool.query('DELETE FROM products WHERE id = ?', [id]);
			return send(res, 204);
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
	async function createUser(it, db = pool, actor = '') {
		const hash = bcrypt.hashSync(String(it.password || ''), 10);
		let legacy = 'operator';
		const ids = [];
		const push = (code) => {
			if (code === 'admin') legacy = 'admin';
		};
		if (Array.isArray(it.role_ids)) {
			for (const rid of it.role_ids) {
				const [rr] = await db.query('SELECT id, code FROM roles WHERE id = ?', [rid]);
				if (!rr[0]) throw new ApiError(400, `角色 ${rid} 不存在`);
				ids.push(rr[0].id);
				push(rr[0].code);
			}
		} else {
			const codes = Array.isArray(it.roles) ? it.roles : typeof it.role === 'string' && it.role.trim() ? [it.role.trim()] : [];
			for (const code of codes) {
				const [rr] = await db.query('SELECT id, code FROM roles WHERE code = ?', [code]);
				// 与 Rust 后端一致：角色编码不存在时报错（导入场景按行失败）
				if (!rr[0]) throw new ApiError(400, `角色「${code}」不存在`);
				ids.push(rr[0].id);
				push(rr[0].code);
			}
		}
		const username = String(it.username ?? '').trim();
		const [r] = await db.query('INSERT INTO users (username, password_hash, display_name, role, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?)', [username, hash, it.display_name || username, legacy, actor, actor]);
		for (const id of ids) await db.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [r.insertId, id]);
		return r.insertId;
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
		// 与 Rust 后端一致：用户名非空且密码至少 6 位
		const username = String(body.username ?? '').trim();
		if (!username) throw new ApiError(400, '用户名不能为空');
		if (String(body.password ?? '').length < 6) throw new ApiError(400, '密码至少 6 位');
		const [dup] = await pool.query('SELECT id FROM users WHERE username = ?', [username]);
		if (dup.length) throw new ApiError(400, `用户名「${username}」已经有了，换个名字吧`);
		const id = await createUser({ ...body, username }, pool, auth.username);
		return send(res, 200, await userOut(id));
	}
	if (p === '/api/users/import' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:permission:import');
		const items = body.items || [];
		let created = 0;
		const failed = [];
		// 与 Rust 后端一致：cols 不回显明文密码（密码列置空）
		const colsOf = (it) => [String(it.username ?? '').trim(), '', it.display_name || '', it.role || (Array.isArray(it.roles) ? it.roles.join(',') : '')];
		// 整体事务：任一行 SQL 出错则全部回滚，避免半截导入
		const conn = await pool.getConnection();
		try {
			await conn.beginTransaction();
			for (let i = 0; i < items.length; i++) {
				const it = items[i];
				const username = String(it.username ?? '').trim();
				// 与 Rust 后端一致：用户名必填、密码至少 6 位
				if (!username) {
					failed.push({ row: i + 1, cols: colsOf(it), reason: '用户名（必填）未填写' });
					continue;
				}
				if (String(it.password ?? '').length < 6) {
					failed.push({ row: i + 1, cols: colsOf(it), reason: '密码至少 6 位' });
					continue;
				}
				const [dup] = await conn.query('SELECT id FROM users WHERE username = ?', [username]);
				if (dup.length) {
					failed.push({ row: i + 1, cols: colsOf(it), reason: `用户名「${username}」已存在` });
					continue;
				}
				// 与 Rust 后端一致：角色编码不存在时该行失败，而非静默建用户
				try {
					await createUser({ ...it, username }, conn, auth.username);
				} catch (e) {
					if (e instanceof ApiError && e.status === 400) {
						failed.push({ row: i + 1, cols: colsOf(it), reason: e.message });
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
		} finally {
			conn.release();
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
			// 与 Rust 后端一致：先做全部输入校验，再进入事务写入
			if (body.password !== undefined) {
				if (String(body.password).length < 6) throw new ApiError(400, '密码至少 6 位');
			}
			let newCodes = [];
			if (body.role_ids !== undefined) {
				if (!Array.isArray(body.role_ids)) throw new ApiError(400, 'role_ids 必须为数组');
				const seen = new Set();
				for (const rid of body.role_ids) {
					if (seen.has(rid)) continue;
					seen.add(rid);
					const [rr] = await pool.query('SELECT id, code FROM roles WHERE id = ?', [rid]);
					if (!rr[0]) throw new ApiError(400, `角色 ${rid} 不存在`);
					newCodes.push(rr[0].code);
				}
			}
			// 与 Rust 后端一致：全部变更在同一事务内提交
			const conn = await pool.getConnection();
			try {
				await conn.beginTransaction();
				if (body.role_ids !== undefined) {
					// 防止移除最后一个管理员（自己的场景单独提示）
					const [hadAdmin] = await conn.query(
						"SELECT ur.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ? AND r.code = 'admin'", [id]);
					if (hadAdmin.length && !newCodes.includes('admin')) {
						if (id === auth.id) throw new ApiError(400, '不能取消自己的管理员角色');
						const [others] = await conn.query(
							"SELECT ur.user_id FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE r.code = 'admin' AND ur.user_id <> ? LIMIT 1", [id]);
						if (!others.length) throw new ApiError(400, '系统必须至少保留一名管理员');
					}
					await conn.query('DELETE FROM user_roles WHERE user_id = ?', [id]);
					for (const rid of [...seen]) await conn.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [id, rid]);
					await conn.query('UPDATE users SET role = ? WHERE id = ?', [newCodes.includes('admin') ? 'admin' : 'operator', id]);
				}
				if (body.display_name !== undefined) await conn.query('UPDATE users SET display_name = ? WHERE id = ?', [body.display_name, id]);
				// token_version +1：该用户此前签发的所有 JWT 立即失效，需重新登录（与 Rust 一致）
				if (body.password !== undefined) {
					await conn.query('UPDATE users SET password_hash = ?, token_version = token_version + 1 WHERE id = ?', [bcrypt.hashSync(body.password, 10), id]);
				}
				await conn.query('UPDATE users SET updated_by = ? WHERE id = ?', [auth.username, id]);
				await conn.commit();
			} catch (e) {
				await conn.rollback();
				throw e;
			} finally {
				conn.release();
			}
			if (body.password !== undefined) {
				await audit(auth.username, 'user.password', tgtName, '修改了用户密码，旧登录态已失效');
			}
			return send(res, 200, await userOut(id));
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:permission:delete');
			if (id === auth.id) throw new ApiError(400, '不可删除当前登录用户');
			const [tgt] = await pool.query('SELECT username FROM users WHERE id = ?', [id]);
			// 与 Rust 后端一致：用户不存在返回 404
			if (!tgt.length) throw new ApiError(404, `用户 ${id} 不存在`);
			// 与 Rust 后端一致：删除绑定 admin 角色的用户前，确保系统仍余其他管理员
			const [isAdmin] = await pool.query(
				"SELECT ur.id FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ? AND r.code = 'admin'", [id]);
			if (isAdmin.length) {
				const [others] = await pool.query(
					"SELECT ur.user_id FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE r.code = 'admin' AND ur.user_id <> ? LIMIT 1", [id]);
				if (!others.length) throw new ApiError(400, '系统必须至少保留一名管理员');
			}
			await pool.query('DELETE FROM user_roles WHERE user_id = ?', [id]);
			await pool.query('DELETE FROM users WHERE id = ?', [id]);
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
		const code = String(body.code ?? '').trim();
		if (!code) throw new ApiError(400, '角色编码不能为空');
		if (!body.name) throw new ApiError(400, '角色名称不能为空');
		const [dup] = await pool.query('SELECT id FROM roles WHERE code = ?', [code]);
		if (dup.length) throw new ApiError(400, `角色编码「${code}」已经有了，换个编码吧`);
		let id;
		try {
			const [r] = await pool.query('INSERT INTO roles (code, name, remark, is_system, created_by, updated_by) VALUES (?, ?, ?, 0, ?, ?)', [code, body.name, body.remark || '', auth.username, auth.username]);
			id = r.insertId;
		} catch (e) {
			// 与 Rust 后端一致：并发下 code 唯一键冲突兜底为 400
			if (e.code === 'ER_DUP_ENTRY') throw new ApiError(400, `角色编码「${code}」已经有了，换个编码吧`);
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
			if (rr[0].code === 'admin') throw new ApiError(403, 'admin 角色拥有全部权限，无需配置');
			const states = body.states || {};
			// 与 Rust 后端一致：校验状态值与权限编码，非法则 400
			const [allPerms] = await pool.query('SELECT code FROM permissions');
			const validCodes = new Set(allPerms.map((r) => r.code));
			for (const [code, state] of Object.entries(states)) {
				if (!['allow', 'deny', 'none'].includes(state)) throw new ApiError(400, `权限状态非法：${state}`);
				if (!validCodes.has(code)) throw new ApiError(400, `未知权限编码：${code}`);
			}
			await pool.query('DELETE FROM role_permissions WHERE role_id = ?', [id]);
			for (const [code, state] of Object.entries(states)) {
				if (!state || state === 'none') continue;
				const [pr] = await pool.query('SELECT id FROM permissions WHERE code = ?', [code]);
				if (pr[0]) await pool.query('INSERT INTO role_permissions (role_id, permission_id, state) VALUES (?, ?, ?)', [id, pr[0].id, state]);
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
			const name = String(body.name ?? '').trim();
			if (!name) throw new ApiError(400, '名称不能为空');
			await pool.query('UPDATE roles SET name = ?, remark = ?, updated_by = ? WHERE id = ?', [name, body.remark || '', auth.username, id]);
			return send(res, 200, await roleOut(id));
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:permission:delete');
			// 与 Rust 后端一致：系统内置角色 403
			if (rows[0].is_system) throw new ApiError(403, '系统内置角色不可删除');
			// 与 Rust 后端一致：角色已分配给用户时拒绝删除
			const [used] = await pool.query('SELECT id FROM user_roles WHERE role_id = ? LIMIT 1', [id]);
			if (used.length) throw new ApiError(400, '该角色已分配给用户，请先解除分配');
			await pool.query('DELETE FROM role_permissions WHERE role_id = ?', [id]);
			await pool.query('DELETE FROM roles WHERE id = ?', [id]);
			return send(res, 204);
		}
	}

	throw new ApiError(404, `未实现的接口: ${m} ${p}`);
}

const server = http.createServer(async (req, res) => {
	if (req.method === 'OPTIONS') return send(res, 204);
	const url = new URL(req.url, 'http://localhost');
	try {
		const body = await readBody(req);
		await handle(req, res, url, body);
	} catch (e) {
		if (e instanceof ApiError) return send(res, e.status, { error: e.message });
		console.error('[api]', e);
		send(res, 500, { error: e.message || '服务器内部错误' });
	}
});

pool
	.query('SELECT 1')
	.then(() => console.log('[api] MySQL connected'))
	.catch((e) => console.error('[api] MySQL connect failed:', e.message));

server.listen(PORT, () => console.log(`[api] listening on :${PORT}`));
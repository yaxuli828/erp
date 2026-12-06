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

function issueToken(id, username, role) {
	const exp = Math.floor(Date.now() / 1000) + 24 * 3600;
	const head = b64url(JSON.stringify({ alg: 'HS256', typ: 'JWT' }));
	const body = b64url(JSON.stringify({ sub: id, username, role, exp }));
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
	return { id: claims.sub, username: claims.username, is_admin: claims.role === 'admin' };
}

async function requirePerm(auth, code) {
	if (auth.is_admin) return;
	const info = await loadUserInfo(auth.id);
	if (!info.permissions.includes(code)) throw new ApiError(403, `缺少权限：${code}`);
}

async function userRoleCodes(userId) {
	const [rows] = await pool.query('SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id WHERE ur.user_id = ?', [userId]);
	return rows.map((r) => r.code);
}

// ---------- 路由 ----------
async function handle(req, res, url, body) {
	const p = url.pathname;
	const m = req.method;

	if (p === '/api/health') return send(res, 200, { status: 'ok', db: 'mysql' });

	// ---- 鉴权 ----
	if (p === '/api/auth/bootstrap') {
		const [[{ n }]] = await pool.query('SELECT COUNT(*) AS n FROM users');
		return send(res, 200, { needs_init: n === 0 });
	}
	if (p === '/api/auth/register' && m === 'POST') {
		const [[{ n }]] = await pool.query('SELECT COUNT(*) AS n FROM users');
		if (n > 0) throw new ApiError(403, '初始化已完成，请直接登录');
		const { username, password, display_name } = body;
		if (!username || !password) throw new ApiError(400, '用户名和密码必填');
		const hash = bcrypt.hashSync(password, 10);
		const [r] = await pool.query(
			"INSERT INTO users (username, password_hash, display_name, role) VALUES (?, ?, ?, 'admin')",
			[username, hash, display_name || '系统管理员']
		);
		const [roles] = await pool.query("SELECT id FROM roles WHERE code = 'admin'");
		if (roles[0]) await pool.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [r.insertId, roles[0].id]);
		return send(res, 200, { token: issueToken(r.insertId, username, 'admin'), expires_in: 86400 });
	}
	if (p === '/api/auth/login' && m === 'POST') {
		const [rows] = await pool.query('SELECT id, username, password_hash, role FROM users WHERE username = ?', [body.username]);
		const user = rows[0];
		if (!user || !bcrypt.compareSync(body.password || '', user.password_hash)) throw new ApiError(401, '用户名或密码错误');
		return send(res, 200, { token: issueToken(user.id, user.username, user.role), expires_in: 86400 });
	}
	if (p === '/api/auth/me') {
		const auth = await getAuth(req);
		return send(res, 200, await loadUserInfo(auth.id));
	}

	// ---- 单位 ----
	if (p === '/api/units' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:units');
		const [rows] = await pool.query('SELECT * FROM units ORDER BY id');
		return send(res, 200, rows);
	}
	if (p === '/api/units' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:units:create');
		const { name, unit_type, alias } = body;
		const uname = String(name ?? '').trim();
		if (!uname) throw new ApiError(400, '名称不能为空');
		const [dup] = await pool.query('SELECT id FROM units WHERE name = ?', [uname]);
		if (dup.length) throw new ApiError(400, `单位「${uname}」已经有了，换个名字吧`);
		await pool.query(
			"INSERT INTO units (name, unit_type, base_rate, source, alias, created_by, updated_by) VALUES (?, ?, ?, 'custom', ?, ?, ?)",
			[uname, unit_type || 'count', unit_type === 'weight' ? body.base_rate ?? null : null, alias || '', auth.username, auth.username]
		);
		const [rows] = await pool.query('SELECT * FROM units WHERE name = ?', [uname]);
		return send(res, 200, rows[0]);
	}
	if (p === '/api/units/import' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:units:import');
		const items = body.items || [];
		let created = 0;
		const failed = [];
		for (let i = 0; i < items.length; i++) {
			const it = items[i];
			const [dup] = await pool.query('SELECT id FROM units WHERE name = ?', [it.name]);
			if (dup.length) {
				failed.push({ row: i + 2, cols: [it.name, it.alias || ''], reason: `「${it.name}」已存在` });
				continue;
			}
			await pool.query(
				"INSERT INTO units (name, unit_type, source, alias, created_by, updated_by) VALUES (?, 'count', 'custom', ?, ?, ?)",
				[it.name, it.alias || '', auth.username, auth.username]
			);
			created++;
		}
		return send(res, 200, { total: items.length, created, failed });
	}
	if (p === '/api/units/convert') {
		const [from] = await pool.query('SELECT base_rate FROM units WHERE name = ?', [url.searchParams.get('from')]);
		const [to] = await pool.query('SELECT base_rate FROM units WHERE name = ?', [url.searchParams.get('to')]);
		if (!from.length || !to.length || from[0].base_rate == null || to[0].base_rate == null) throw new ApiError(400, '换算单位需为计重单位');
		const qty = Number(url.searchParams.get('qty') || 0);
		return send(res, 200, { result: (qty * from[0].base_rate) / to[0].base_rate });
	}
	let mm = p.match(/^\/api\/units\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		const [rows] = await pool.query('SELECT source, name FROM units WHERE id = ?', [id]);
		if (!rows.length) throw new ApiError(404, '单位不存在');
		if (rows[0].source === 'system') throw new ApiError(400, '系统内置单位不可修改');
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:units:update');
			const uname = String(body.name ?? '').trim();
			if (!uname) throw new ApiError(400, '名称不能为空');
			const [dup] = await pool.query('SELECT id FROM units WHERE name = ? AND id <> ?', [uname, id]);
			if (dup.length) throw new ApiError(400, `单位「${uname}」已经有了，换个名字吧`);
			await pool.query('UPDATE units SET name = ?, alias = ?, updated_by = ? WHERE id = ?', [uname, body.alias || '', auth.username, id]);
			const [u] = await pool.query('SELECT * FROM units WHERE id = ?', [id]);
			return send(res, 200, u[0]);
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:units:delete');
			const [used] = await pool.query('SELECT id FROM products WHERE unit = ? LIMIT 1', [rows[0].name]);
			if (used.length) throw new ApiError(400, `单位「${rows[0].name}」已被商品使用，不可删除`);
			await pool.query('DELETE FROM units WHERE id = ?', [id]);
			return send(res, 204);
		}
	}

	// ---- 分类 ----
	const CAT_SELECT = `SELECT c.id, c.name, c.level, c.parent_id, p.name AS parent_name,
		c.created_by, c.updated_by,
		DATE_FORMAT(c.created_at, '%Y-%m-%d %H:%i:%s') AS created_at,
		DATE_FORMAT(c.updated_at, '%Y-%m-%d %H:%i:%s') AS updated_at
		FROM categories c LEFT JOIN categories p ON p.id = c.parent_id`;
	if (p === '/api/categories' && m === 'GET') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:categories');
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
			if (!parent) throw new ApiError(400, '上级分类不存在');
		}
		const level = parent ? parent.level + 1 : 1;
		if (level > 3) throw new ApiError(400, '最多三级分类');
		const [dup] = await pool.query('SELECT id FROM categories WHERE name = ? AND parent_id <=> ?', [name, parent ? parent.id : null]);
		if (dup.length) throw new ApiError(400, `同级下已有「${name}」，换个名字吧`);
		const [r] = await pool.query('INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)', [name, level, parent ? parent.id : null, auth.username, auth.username]);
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
			const [r] = await pool.query('INSERT INTO categories (name, level, parent_id, created_by, updated_by) VALUES (?, ?, ?, ?, ?)', [name, level, parent_id, auth.username, auth.username]);
			if (!by_name.has(name)) by_name.set(name, []);
			by_name.get(name).push({ id: r.insertId, name, level, parent_id });
			created++;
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
			await pool.query('UPDATE categories SET name = ?, updated_by = ? WHERE id = ?', [name, auth.username, id]);
			return send(res, 200, { id });
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:categories:delete');
			const [kids] = await pool.query('SELECT id FROM categories WHERE parent_id = ?', [id]);
			if (kids.length) throw new ApiError(400, '存在子分类，不可删除');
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
		DATE_FORMAT(p.created_at, '%Y-%m-%d %H:%i:%s') AS created_at,
		DATE_FORMAT(p.updated_at, '%Y-%m-%d %H:%i:%s') AS updated_at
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
		if (!cat.length) throw new ApiError(400, '分类不存在');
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
		// 商品编码：SP + 10 位序号，逐步递增
		const [mx] = await pool.query(
			"SELECT MAX(CAST(SUBSTRING(code, 3) AS UNSIGNED)) AS n FROM products WHERE code LIKE 'SP%'"
		);
		const code = 'SP' + String((mx[0].n || 0) + 1).padStart(10, '0');
		const bcList = normalizeBarcodes(body.barcode, body.barcodes);
		await checkBarcodesUnique(bcList, 0);
		const [ins] = await pool.query(
			'INSERT INTO products (code, name, category_id, product_type, unit, spec, created_by, updated_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
			[code, name, cid, type, unit, String(body.spec ?? '').trim(), auth.username, auth.username]
		);
		for (const it of bcList) {
			await pool.query(
				'INSERT INTO product_barcodes (product_id, barcode, is_primary) VALUES (?, ?, ?)',
				[ins.insertId, it.barcode, it.is_primary]
			);
		}
		const [rows] = await pool.query(PROD_SELECT + ' WHERE p.id = ?', [ins.insertId]);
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
			if (!cat.length) throw new ApiError(400, '分类不存在');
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
			await pool.query(
				'UPDATE products SET name = ?, category_id = ?, unit = ?, spec = ?, updated_by = ? WHERE id = ?',
				[name, cid, unit, String(body.spec ?? '').trim(), auth.username, id]
			);
			await pool.query('DELETE FROM product_barcodes WHERE product_id = ?', [id]);
			for (const it of bcList) {
				await pool.query(
					'INSERT INTO product_barcodes (product_id, barcode, is_primary) VALUES (?, ?, ?)',
					[id, it.barcode, it.is_primary]
				);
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
		await requirePerm(auth, 'menu:permission');
		const [rows] = await pool.query(
			`SELECT id, username, display_name, role, created_by, updated_by,
			 DATE_FORMAT(created_at, '%Y-%m-%d %H:%i:%s') AS created_at,
			 DATE_FORMAT(updated_at, '%Y-%m-%d %H:%i:%s') AS updated_at
			 FROM users ORDER BY id`
		);
		for (const r of rows) r.roles = await userRoleCodes(r.id);
		return send(res, 200, rows);
	}
	// 与 Rust 后端一致：角色用 role_ids；导入场景兼容 roles(码数组)/role(码字符串)
	async function createUser(it) {
		const hash = bcrypt.hashSync(it.password || '123456', 10);
		let legacy = 'operator';
		const ids = [];
		const push = (code) => {
			if (code === 'admin') legacy = 'admin';
		};
		if (Array.isArray(it.role_ids)) {
			for (const rid of it.role_ids) {
				const [rr] = await pool.query('SELECT id, code FROM roles WHERE id = ?', [rid]);
				if (!rr[0]) throw new ApiError(400, `角色 ${rid} 不存在`);
				ids.push(rr[0].id);
				push(rr[0].code);
			}
		} else {
			const codes = Array.isArray(it.roles) ? it.roles : typeof it.role === 'string' && it.role.trim() ? [it.role.trim()] : [];
			for (const code of codes) {
				const [rr] = await pool.query('SELECT id, code FROM roles WHERE code = ?', [code]);
				if (rr[0]) {
					ids.push(rr[0].id);
					push(rr[0].code);
				}
			}
		}
		const [r] = await pool.query('INSERT INTO users (username, password_hash, display_name, role) VALUES (?, ?, ?, ?)', [it.username, hash, it.display_name || it.username, legacy]);
		for (const id of ids) await pool.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [r.insertId, id]);
		return r.insertId;
	}
	if (p === '/api/users' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:users:create');
		if (!body.username) throw new ApiError(400, '用户名不能为空');
		if (!body.password) throw new ApiError(400, '密码不能为空');
		const [dup] = await pool.query('SELECT id FROM users WHERE username = ?', [body.username]);
		if (dup.length) throw new ApiError(400, `用户名「${body.username}」已经有了，换个名字吧`);
		const id = await createUser(body, auth.username);
		return send(res, 200, { id, username: body.username });
	}
	if (p === '/api/users/import' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'btn:users:import');
		const items = body.items || [];
		let created = 0;
		const failed = [];
		for (let i = 0; i < items.length; i++) {
			const it = items[i];
			const [dup] = await pool.query('SELECT id FROM users WHERE username = ?', [it.username]);
			if (dup.length) {
				failed.push({ row: i + 2, cols: [it.username, it.password || '', it.display_name || '', (it.roles || []).join(',')], reason: `用户名「${it.username}」已存在` });
				continue;
			}
			await createUser(it, auth.username);
			created++;
		}
		return send(res, 200, { total: items.length, created, failed });
	}
	mm = p.match(/^\/api\/users\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		if (m === 'PUT') {
			await requirePerm(auth, 'btn:users:update');
			// 与 Rust 后端一致：role_ids 重设角色，并同步 legacy role 列；禁止取消自己的管理员角色
			if (Array.isArray(body.role_ids)) {
				const codes = [];
				for (const rid of body.role_ids) {
					const [rr] = await pool.query('SELECT id, code FROM roles WHERE id = ?', [rid]);
					if (!rr[0]) throw new ApiError(400, `角色 ${rid} 不存在`);
					codes.push(rr[0].code);
				}
				if (id === auth.id && !codes.includes('admin')) throw new ApiError(400, '不能取消自己的管理员角色');
				await pool.query('DELETE FROM user_roles WHERE user_id = ?', [id]);
				for (const rid of body.role_ids) await pool.query('INSERT INTO user_roles (user_id, role_id) VALUES (?, ?)', [id, rid]);
				await pool.query('UPDATE users SET role = ? WHERE id = ?', [codes.includes('admin') ? 'admin' : 'operator', id]);
			}
			if (body.display_name !== undefined) await pool.query('UPDATE users SET display_name = ? WHERE id = ?', [body.display_name, id]);
			if (body.password) await pool.query('UPDATE users SET password_hash = ? WHERE id = ?', [bcrypt.hashSync(body.password, 10), id]);
			const [u] = await pool.query('SELECT id, username, display_name, role FROM users WHERE id = ?', [id]);
			if (!u.length) throw new ApiError(404, '用户不存在');
			const out = u[0];
			out.roles = await userRoleCodes(id);
			return send(res, 200, out);
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'btn:users:delete');
			if (id === auth.id) throw new ApiError(400, '不可删除当前登录用户');
			await pool.query('DELETE FROM user_roles WHERE user_id = ?', [id]);
			await pool.query('DELETE FROM users WHERE id = ?', [id]);
			return send(res, 204);
		}
	}

	// ---- 角色 / 权限 ----
	if (p === '/api/permissions') {
		const auth = await getAuth(req);
		const [rows] = await pool.query('SELECT id, code, type, name, parent_code, sort_order FROM permissions ORDER BY sort_order, id');
		return send(res, 200, rows);
	}
	if (p === '/api/roles' && m === 'GET') {
		const auth = await getAuth(req);
		const [rows] = await pool.query('SELECT id, code, name, remark, is_system FROM roles ORDER BY id');
		return send(res, 200, rows);
	}
	if (p === '/api/roles' && m === 'POST') {
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:permission:roles');
		const code = String(body.code ?? '').trim();
		if (!code) throw new ApiError(400, '角色编码不能为空');
		if (!body.name) throw new ApiError(400, '角色名称不能为空');
		const [dup] = await pool.query('SELECT id FROM roles WHERE code = ?', [code]);
		if (dup.length) throw new ApiError(400, `角色编码「${code}」已经有了，换个编码吧`);
		const [r] = await pool.query('INSERT INTO roles (code, name, remark, is_system) VALUES (?, ?, ?, 0)', [code, body.name, body.remark || '']);
		return send(res, 200, { id: r.insertId, code, name: body.name, remark: body.remark || '' });
	}
	mm = p.match(/^\/api\/roles\/(\d+)\/permissions$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		await requirePerm(auth, 'menu:permission:roles');
		if (m === 'GET') {
			const [rows] = await pool.query('SELECT p.code, rp.state FROM role_permissions rp JOIN permissions p ON p.id = rp.permission_id WHERE rp.role_id = ?', [id]);
			const states = {};
			for (const r of rows) states[r.code] = r.state;
			return send(res, 200, states);
		}
		if (m === 'PUT') {
			const states = body.states || {};
			await pool.query('DELETE FROM role_permissions WHERE role_id = ?', [id]);
			for (const [code, state] of Object.entries(states)) {
				if (!state || state === 'none') continue;
				const [pr] = await pool.query('SELECT id FROM permissions WHERE code = ?', [code]);
				if (pr[0]) await pool.query('INSERT INTO role_permissions (role_id, permission_id, state) VALUES (?, ?, ?)', [id, pr[0].id, state]);
			}
			return send(res, 200, { ok: true });
		}
	}
	mm = p.match(/^\/api\/roles\/(\d+)$/);
	if (mm) {
		const id = Number(mm[1]);
		const auth = await getAuth(req);
		const [rows] = await pool.query('SELECT is_system FROM roles WHERE id = ?', [id]);
		if (!rows.length) throw new ApiError(404, '角色不存在');
		if (m === 'PUT') {
			await requirePerm(auth, 'menu:permission:roles');
			if (rows[0].is_system) throw new ApiError(400, '系统内置角色不可修改');
			await pool.query('UPDATE roles SET name = ?, remark = ? WHERE id = ?', [body.name, body.remark || '', id]);
			return send(res, 200, { id });
		}
		if (m === 'DELETE') {
			await requirePerm(auth, 'menu:permission:roles');
			if (rows[0].is_system) throw new ApiError(400, '系统内置角色不可删除');
			await pool.query('DELETE FROM role_permissions WHERE role_id = ?', [id]);
			await pool.query('DELETE FROM user_roles WHERE role_id = ?', [id]);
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
// 预览用轻量 stub 后端：内存数据模拟 Axum 后端接口（沙箱内无 Rust 工具链与 MySQL）
const http = require('http');

let unitId = 100, catId = 100, userId = 100, roleId = 100;

const units = [
	{ id: 1, name: '个', unit_type: 'count', base_rate: null, source: 'system', alias: 'PCS', created_by: 'system', updated_by: 'system', created_at: '2026-12-01 10:00:00', updated_at: '2026-12-01 10:00:00' },
	{ id: 2, name: '千克', unit_type: 'weight', base_rate: 1, source: 'system', alias: 'KG', created_by: 'system', updated_by: 'system', created_at: '2026-12-01 10:00:00', updated_at: '2026-12-01 10:00:00' },
	{ id: 3, name: '箱', unit_type: 'count', base_rate: null, source: 'custom', alias: 'CTN', created_by: 'admin', updated_by: 'admin', created_at: '2026-12-02 09:30:00', updated_at: '2026-12-02 09:30:00' },
	{ id: 4, name: '克', unit_type: 'weight', base_rate: 0.001, source: 'custom', alias: 'G', created_by: 'admin', updated_by: 'admin', created_at: '2026-12-03 14:20:00', updated_at: '2026-12-03 14:20:00' },
];

const categories = [
	{ id: 1, name: '电子产品', parent_id: null, parent_name: '', sort: 1, created_at: '2026-12-01 10:00:00' },
	{ id: 2, name: '手机', parent_id: 1, parent_name: '电子产品', sort: 1, created_at: '2026-12-01 10:05:00' },
	{ id: 3, name: '笔记本电脑', parent_id: 1, parent_name: '电子产品', sort: 2, created_at: '2026-12-01 10:06:00' },
	{ id: 4, name: '服装', parent_id: null, parent_name: '', sort: 2, created_at: '2026-12-02 11:00:00' },
];

const users = [
	{ id: 1, username: 'admin', display_name: '系统管理员', roles: ['系统管理员'], status: 'active', created_at: '2026-12-01 10:00:00' },
	{ id: 2, username: 'wangfang', display_name: '王芳', roles: ['采购员'], status: 'active', created_at: '2026-12-02 09:00:00' },
	{ id: 3, username: 'liuyang', display_name: '刘洋', roles: ['仓库管理员'], status: 'active', created_at: '2026-12-03 15:30:00' },
];

const roles = [
	{ id: 1, code: 'admin', name: '系统管理员', remark: '拥有全部权限' },
	{ id: 2, code: 'purchaser', name: '采购员', remark: '采购相关权限' },
	{ id: 3, code: 'warehouse', name: '仓库管理员', remark: '仓库相关权限' },
];

const permissions = [
	{ code: 'menu:dashboard', name: '菜单：仪表盘', group: '菜单' },
	{ code: 'menu:products', name: '菜单：商品主数据', group: '菜单' },
	{ code: 'menu:units', name: '菜单：单位维护', group: '菜单' },
	{ code: 'menu:categories', name: '菜单：分类维护', group: '菜单' },
	{ code: 'menu:permission', name: '菜单：权限管理', group: '菜单' },
	{ code: 'menu:permission:users', name: '菜单：用户管理', group: '菜单' },
	{ code: 'menu:permission:roles', name: '菜单：角色管理', group: '菜单' },
	{ code: 'btn:units:add', name: '按钮：单位新增', group: '单位' },
	{ code: 'btn:units:edit', name: '按钮：单位编辑', group: '单位' },
	{ code: 'btn:units:delete', name: '按钮：单位删除', group: '单位' },
	{ code: 'btn:units:import', name: '按钮：单位导入', group: '单位' },
	{ code: 'btn:categories:add', name: '按钮：分类新增', group: '分类' },
	{ code: 'btn:categories:edit', name: '按钮：分类编辑', group: '分类' },
	{ code: 'btn:categories:delete', name: '按钮：分类删除', group: '分类' },
	{ code: 'btn:categories:import', name: '按钮：分类导入', group: '分类' },
	{ code: 'btn:users:add', name: '按钮：用户新增', group: '用户' },
	{ code: 'btn:users:edit', name: '按钮：用户编辑', group: '用户' },
	{ code: 'btn:users:delete', name: '按钮：用户删除', group: '用户' },
	{ code: 'btn:users:import', name: '按钮：用户导入', group: '用户' },
];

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

function now() {
	return new Date().toISOString().replace('T', ' ').slice(0, 19);
}

const server = http.createServer((req, res) => {
	if (req.method === 'OPTIONS') return send(res, 204);
	const url = new URL(req.url, 'http://localhost');
	const p = url.pathname;
	let body = '';
	req.on('data', (c) => (body += c));
	req.on('end', () => {
		let data = {};
		try { data = body ? JSON.parse(body) : {}; } catch { data = {}; }

		// 健康检查
		if (p === '/api/health' || p === '/health') return send(res, 200, { status: 'ok', db: 'stub' });

		// 鉴权
		if (p === '/api/auth/bootstrap') return send(res, 200, { needs_init: false });
		if (p === '/api/auth/login' || p === '/api/auth/register') {
			return send(res, 200, { token: 'stub-preview-token', expires_in: 86400 });
		}
		if (p === '/api/auth/me') {
			return send(res, 200, {
				id: 1, username: data.username || 'admin', display_name: '系统管理员',
				role: 'admin', roles: ['admin'], permissions: [], is_admin: true,
			});
		}

		// 单位
		if (p === '/api/units' && req.method === 'GET') return send(res, 200, units);
		if (p === '/api/units' && req.method === 'POST') {
			const u = { id: ++unitId, unit_type: 'count', base_rate: null, source: 'custom', alias: '', created_by: 'admin', updated_by: 'admin', created_at: now(), updated_at: now(), ...data };
			units.push(u); return send(res, 200, u);
		}
		if (p === '/api/units/convert') return send(res, 200, { result: 0 });
		if (p === '/api/units/import' && req.method === 'POST') {
			const items = data.items || [];
			let created = 0;
			for (const it of items) {
				if (units.some((u) => u.name === it.name)) continue;
				units.push({ id: ++unitId, unit_type: 'count', base_rate: null, source: 'custom', alias: it.alias || '', created_by: 'admin', updated_by: 'admin', created_at: now(), updated_at: now(), ...it });
				created++;
			}
			return send(res, 200, { total: items.length, created, failed: [] });
		}
		if (/^\/api\/units\/\d+$/.test(p) && req.method === 'PUT') {
			const u = units.find((x) => x.id === Number(p.split('/').pop()));
			if (u) Object.assign(u, data, { updated_at: now() });
			return send(res, 200, u || {});
		}
		if (/^\/api\/units\/\d+$/.test(p) && req.method === 'DELETE') {
			const i = units.findIndex((x) => x.id === Number(p.split('/').pop()));
			if (i >= 0) units.splice(i, 1);
			return send(res, 204);
		}

		// 分类
		if (p === '/api/categories' && req.method === 'GET') return send(res, 200, categories);
		if (p === '/api/categories' && req.method === 'POST') {
			const parent = categories.find((c) => c.id === data.parent_id);
			const c = { id: ++catId, sort: 0, created_at: now(), parent_name: parent ? parent.name : '', ...data };
			categories.push(c); return send(res, 200, c);
		}
		if (p === '/api/categories/import' && req.method === 'POST') {
			const items = data.items || [];
			let created = 0;
			for (const it of items) {
				if (categories.some((c) => c.name === it.name)) continue;
				const parent = categories.find((c) => c.name === (it.parent_name || ''));
				categories.push({ id: ++catId, sort: 0, created_at: now(), parent_id: parent ? parent.id : null, parent_name: parent ? parent.name : (it.parent_name || ''), ...it, parent_id: parent ? parent.id : (it.parent_id ?? null) });
				created++;
			}
			return send(res, 200, { total: items.length, created, failed: [] });
		}
		if (/^\/api\/categories\/\d+$/.test(p) && req.method === 'PUT') {
			const c = categories.find((x) => x.id === Number(p.split('/').pop()));
			if (c) Object.assign(c, data);
			return send(res, 200, c || {});
		}
		if (/^\/api\/categories\/\d+$/.test(p) && req.method === 'DELETE') {
			const i = categories.findIndex((x) => x.id === Number(p.split('/').pop()));
			if (i >= 0) categories.splice(i, 1);
			return send(res, 204);
		}

		// 用户
		if (p === '/api/users' && req.method === 'GET') return send(res, 200, users);
		if (p === '/api/users' && req.method === 'POST') {
			const u = { id: ++userId, roles: [], status: 'active', created_at: now(), ...data };
			users.push(u); return send(res, 200, u);
		}
		if (p === '/api/users/import' && req.method === 'POST') {
			const items = data.items || [];
			let created = 0;
			for (const it of items) {
				if (users.some((u) => u.username === it.username)) continue;
				users.push({ id: ++userId, roles: it.roles || [], status: 'active', created_at: now(), username: it.username, display_name: it.display_name || it.username });
				created++;
			}
			return send(res, 200, { total: items.length, created, failed: [] });
		}
		if (/^\/api\/users\/\d+$/.test(p) && req.method === 'PUT') {
			const u = users.find((x) => x.id === Number(p.split('/').pop()));
			if (u) Object.assign(u, data);
			return send(res, 200, u || {});
		}
		if (/^\/api\/users\/\d+$/.test(p) && req.method === 'DELETE') {
			const i = users.findIndex((x) => x.id === Number(p.split('/').pop()));
			if (i >= 0) users.splice(i, 1);
			return send(res, 204);
		}

		// 角色 / 权限
		if (p === '/api/roles' && req.method === 'GET') return send(res, 200, roles);
		if (p === '/api/roles' && req.method === 'POST') {
			const r = { id: ++roleId, ...data };
			roles.push(r); return send(res, 200, r);
		}
		if (p === '/api/permissions') return send(res, 200, permissions);
		if (/^\/api\/roles\/\d+\/permissions$/.test(p) && req.method === 'GET') return send(res, 200, []);
		if (/^\/api\/roles\/\d+\/permissions$/.test(p) && req.method === 'PUT') return send(res, 200, { ok: true });
		if (/^\/api\/roles\/\d+$/.test(p) && req.method === 'PUT') {
			const r = roles.find((x) => x.id === Number(p.split('/')[3]));
			if (r) Object.assign(r, data);
			return send(res, 200, r || {});
		}
		if (/^\/api\/roles\/\d+$/.test(p) && req.method === 'DELETE') {
			const i = roles.findIndex((x) => x.id === Number(p.split('/')[3]));
			if (i >= 0) roles.splice(i, 1);
			return send(res, 204);
		}

		console.log(`[stub] unhandled ${req.method} ${p}`);
		send(res, 404, { error: `stub 未实现: ${req.method} ${p}` });
	});
});

server.listen(8080, () => console.log('stub backend listening on :8080'));
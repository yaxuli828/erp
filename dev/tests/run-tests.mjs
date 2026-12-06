// ERP 自动化测试入口：
//  1) API 契约测试：在独立测试库 erp_test 上起一个 api-server 实例，逐条断言接口行为；
//  2) 前端解析测试：node frontend/tests/parse.test.mjs。
// 用法：node dev/tests/run-tests.mjs （需要本机 MySQL 与 dev/ 下的依赖）
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const devDir = path.resolve(here, '..');
const repoRoot = path.resolve(devDir, '..');
const MYSQL_BIN = 'mysql';
const SOCKET = '/run/mysqld/mysqld.sock';
const PORT = 8090;
const BASE = `http://127.0.0.1:${PORT}`;

let pass = 0;
let fail = 0;
function check(name, cond, extra) {
	if (cond) {
		pass++;
		console.log(`PASS ${name}`);
	} else {
		fail++;
		console.log(`FAIL ${name}${extra ? ' :: ' + JSON.stringify(extra) : ''}`);
	}
}

function mysql(sql, db) {
	const args = [`--socket=${SOCKET}`, '-uroot', '-proot', ...(db ? [db] : []), '-e', sql];
	return execFileSync(MYSQL_BIN, args, { encoding: 'utf8' });
}

let token = null;
async function api(method, p, body, useToken = true) {
	const headers = { 'Content-Type': 'application/json' };
	if (useToken && token) headers.Authorization = `Bearer ${token}`;
	const res = await fetch(BASE + p, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
	let data = null;
	try {
		data = await res.json();
	} catch {}
	return { status: res.status, data };
}

async function main() {
	// ---- 测试库准备 ----
	mysql('DROP DATABASE IF EXISTS erp_test;');
	mysql('CREATE DATABASE erp_test DEFAULT CHARSET utf8mb4 COLLATE utf8mb4_unicode_ci;');
	const migDir = path.join(repoRoot, 'backend', 'migrations');
	for (const f of fs.readdirSync(migDir).sort()) {
		if (!f.endsWith('.sql')) continue;
		mysql(fs.readFileSync(path.join(migDir, f), 'utf8'), 'erp_test');
	}

	// ---- 起 api-server ----
	const server = spawn('node', ['api-server.js'], {
		cwd: devDir,
		env: { ...process.env, PORT: String(PORT), MYSQL_DATABASE: 'erp_test' },
		stdio: ['ignore', 'pipe', 'pipe'],
	});
	let up = false;
	for (let i = 0; i < 50 && !up; i++) {
		try {
			const r = await fetch(`${BASE}/api/health`);
			up = r.ok;
		} catch {}
		if (!up) await new Promise((r) => setTimeout(r, 200));
	}
	if (!up) {
		console.log('FAIL api-server 启动失败');
		process.exit(1);
	}

	try {
		// ---- 健康与初始化 ----
		let r = await api('GET', '/api/health', undefined, false);
		check('health 返回 ok', r.status === 200 && r.data.status === 'ok');
		r = await api('GET', '/api/auth/bootstrap', undefined, false);
		check('初始库 needs_init=true', r.status === 200 && r.data.needs_init === true);

		r = await api('POST', '/api/auth/register', { username: 'admin', password: 'admin123', display_name: '系统管理员' }, false);
		check('注册管理员成功', r.status === 200 && !!r.data.token);
		token = r.data.token;
		r = await api('POST', '/api/auth/register', { username: 'x', password: '123456' }, false);
		check('已初始化后注册被拒 403', r.status === 403);
		r = await api('POST', '/api/auth/login', { username: 'admin', password: 'wrong' }, false);
		check('错误密码 401', r.status === 401);
		r = await api('GET', '/api/auth/me');
		check('me 返回管理员身份', r.status === 200 && r.data.is_admin === true && r.data.username === 'admin');

		// ---- 单位 ----
		r = await api('GET', '/api/units');
		check('单位种子 11 条', r.status === 200 && r.data.length === 11, r.data?.length);
		r = await api('POST', '/api/units', { name: '测试单位', alias: 'T1' });
		check('新增单位成功', r.status === 200 && r.data.name === '测试单位');
		const customId = r.data.id;
		r = await api('POST', '/api/units', { name: '测试单位' });
		check('重名新增被拒', r.status >= 400);
		r = await api('PUT', '/api/units/1', { name: 'g' });
		check('系统内置单位不可改 400', r.status === 400);
		r = await api('PUT', `/api/units/${customId}`, { name: '测试单位改', alias: 'T2' });
		check('手动单位可修改', r.status === 200);
		r = await api('DELETE', `/api/units/${customId}`);
		check('手动单位可删除', r.status === 204);
		r = await api('POST', '/api/units/import', { items: [{ name: '导入甲', alias: 'a' }, { name: '导入甲', alias: 'a' }, { name: '导入乙', alias: 'b' }] });
		check('单位导入：2 成功 1 重复失败', r.status === 200 && r.data.created === 2 && r.data.failed.length === 1, r.data);

		// ---- 分类 ----
		r = await api('POST', '/api/categories/import', {
			items: [
				{ name: '测根', parent: '' },
				{ name: '测子', parent: '测根' },
				{ name: '测孙', parent: '测子' },
				{ name: '测孤儿', parent: '不存在的上级' },
			],
		});
		check('分类导入：3 成功 1 失败', r.status === 200 && r.data.created === 3 && r.data.failed.length === 1, r.data);
		const cats = (await api('GET', '/api/categories')).data;
		const gen = cats.find((c) => c.name === '测根');
		const zi = cats.find((c) => c.name === '测子');
		const sun = cats.find((c) => c.name === '测孙');
		check('分类层级 1/2/3 正确', gen?.level === 1 && zi?.level === 2 && sun?.level === 3, { gen, zi, sun });
		check('分类上级名称回填', zi?.parent_name === '测根');
		r = await api('POST', '/api/categories/import', { items: [{ name: '测根', parent: '' }] });
		check('同级重名导入被拒', r.status === 200 && r.data.created === 0 && r.data.failed.length === 1);
		r = await api('POST', '/api/categories', { name: '带子分类', parent_id: null });
		const rootId = r.data.id;
		r = await api('POST', '/api/categories', { name: '子', parent_id: rootId });
		check('新增子分类 level=2', r.status === 200 && r.data.level === 2);
		r = await api('DELETE', `/api/categories/${rootId}`);
		check('有子分类不可删 400', r.status === 400);

		// ---- 商品 ----
		r = await api('POST', '/api/products', { name: '测试计重品', category_id: gen.id, product_type: 'weight', unit: 'kg' });
		check('新增计重商品成功', r.status === 200 && r.data.product_type === 'weight', r.data);
		check('商品编码自增起始 SP0000000001', r.data.code === 'SP0000000001', r.data);
		const prodId = r.data.id;
		r = await api('POST', '/api/products', { name: '测试计重品', category_id: gen.id, product_type: 'weight' });
		check('同分类重名商品被拒', r.status === 400);
		r = await api('POST', '/api/products', { name: '类型不匹配', category_id: gen.id, product_type: 'weight', unit: '个' });
		check('单位与类型不匹配被拒', r.status === 400);
		r = await api('POST', '/api/products', { name: '不存在单位', category_id: gen.id, product_type: 'count', unit: '火星单位' });
		check('不存在的单位被拒', r.status === 400);
		r = await api('POST', '/api/products', { name: '测试计数品', category_id: zi.id, product_type: 'count', unit: '个' });
		check('新增计数商品成功', r.status === 200 && r.data.product_type === 'count');
		check('商品编码递增 SP0000000002', r.data.code === 'SP0000000002', r.data);
		r = await api('GET', `/api/products?category_id=${gen.id}`);
		check('按分类过滤正确', r.status === 200 && r.data.length === 1 && r.data[0].id === prodId, r.data);
		r = await api('GET', '/api/products?q=测试');
		check('搜索命中 2 条', r.status === 200 && r.data.length === 2, r.data?.length);
		r = await api('POST', '/api/products', { name: '别名商品', category_id: gen.id, product_type: 'weight', unit: 'kg' });
		check('第二条计重商品创建成功', r.status === 200);
		r = await api('PUT', `/api/products/${prodId}`, { name: '别名商品', category_id: gen.id, unit: 'kg' });
		check('编辑重名被拒', r.status === 400);
		r = await api('PUT', `/api/products/${prodId}`, { name: '计重品改名', category_id: gen.id, unit: 'kg' });
		check('商品编辑成功', r.status === 200 && r.data.name === '计重品改名', r.data);
		r = await api('PUT', `/api/products/${prodId}`, { name: '计重品改名', category_id: gen.id, unit: '个' });
		check('编辑单位不匹配被拒', r.status === 400);
		r = await api('POST', '/api/products', { name: '无单位商品', category_id: gen.id, product_type: 'count' });
		check('缺基本单位创建被拒', r.status === 400);
		r = await api('PUT', `/api/products/${prodId}`, { name: '计重品改名', category_id: gen.id });
		check('缺基本单位编辑被拒', r.status === 400);
		r = await api('GET', `/api/products/${prodId}`);
		check('按 id 读取商品', r.status === 200 && r.data.code === 'SP0000000001');
		r = await api('POST', '/api/products', {
			name: '多条码商品',
			category_id: zi.id,
			product_type: 'count',
			unit: '个',
			barcode: 'BC001',
			barcodes: ['BC002', 'BC003']
		});
		check('一品多条码创建成功', r.status === 200 && r.data.barcode === 'BC001' && r.data.extra_count === 2, r.data);
		r = await api('POST', '/api/products', { name: '条码撞车', category_id: gen.id, product_type: 'count', barcode: 'BC001' });
		check('条码全局唯一被拒', r.status === 400);
		r = await api('GET', '/api/products?q=BC003');
		check('附加条码可搜到', r.status === 200 && r.data.length === 1 && r.data[0].name === '多条码商品', r.data);
		const multiId = r.data[0].id;
		r = await api('GET', `/api/products/${multiId}`);
		check('按 id 回读全部条码', r.status === 200 && r.data.barcodes.join(',') === 'BC001,BC002,BC003', r.data);
		r = await api('PUT', `/api/products/${multiId}`, { name: '多条码商品改', category_id: zi.id, unit: '个', barcode: '', barcodes: ['BC009'] });
		check('编辑后条码整体替换', r.status === 200 && r.data.barcode === 'BC009' && r.data.extra_count === 0, r.data);
		r = await api('POST', '/api/products', { name: '待删除商品', category_id: zi.id, product_type: 'count', unit: '个' });
		const delId = r.data.id;
		r = await api('DELETE', `/api/products/${delId}`);
		check('删除商品成功', r.status === 204);
		r = await api('GET', `/api/products/${delId}`);
		check('删除后读取 404', r.status === 404);
		r = await api('POST', '/api/products', { name: '引用单位品', category_id: zi.id, product_type: 'count', unit: '个' });
		check('创建引用单位商品', r.status === 200);
		const geUnit = (await api('GET', '/api/units')).data.find((u) => u.name === '个');
		r = await api('DELETE', `/api/units/${geUnit.id}`);
		check('被商品引用的单位不可删', r.status === 400);

		// ---- 用户 ----
		r = await api('POST', '/api/users', { username: 'u1', password: '123456', display_name: '用户一', role_ids: [1] });
		check('新增用户成功', r.status === 200);
		const u1 = r.data.id;
		r = await api('GET', '/api/users');
		check('用户列表含角色码', r.status === 200 && r.data.length === 2 && r.data.find((u) => u.id === u1)?.roles?.includes('admin'));
		r = await api('PUT', `/api/users/${u1}`, { display_name: '用户一改' });
		check('修改显示名成功', r.status === 200);
		r = await api('PUT', '/api/users/1', { role_ids: [] });
		check('不能取消自己的管理员角色 400', r.status === 400, r.data);
		r = await api('POST', '/api/users/import', { items: [{ username: 'u2', password: '123456', display_name: '用户二', role: '' }] });
		check('用户导入 1 条成功', r.status === 200 && r.data.created === 1, r.data);

		// ---- 角色 / 权限 ----
		r = await api('GET', '/api/roles');
		check('角色含 admin', r.status === 200 && r.data.some((x) => x.code === 'admin'));
		r = await api('GET', '/api/permissions');
		check('权限种子 42 条', r.status === 200 && r.data.length === 42, r.data?.length);
		r = await api('PUT', '/api/roles/1/permissions', { states: { 'menu:dashboard': 'allow' } });
		check('保存角色权限成功', r.status === 200);
		r = await api('GET', '/api/roles/1/permissions');
		check('角色权限回读一致', r.status === 200 && r.data['menu:dashboard'] === 'allow', r.data);

		// ---- 404 ----
		r = await api('GET', '/api/nope');
		check('未知路由 404', r.status === 404);
	} finally {
		server.kill('SIGTERM');
		mysql('DROP DATABASE IF EXISTS erp_test;');
	}

	// ---- 前端解析测试 ----
	console.log('\n--- 前端解析测试 ---');
	const child = spawn('node', [path.join(repoRoot, 'frontend', 'tests', 'parse.test.mjs')], { stdio: 'inherit' });
	await new Promise((res) => child.on('exit', (code) => {
		if (code === 0) pass += 0; else fail += 1;
		res();
	}));

	console.log(`\n总计：${pass} passed, ${fail} failed`);
	process.exit(fail ? 1 : 0);
}

main().catch((e) => {
	console.error('测试执行异常:', e);
	process.exit(1);
});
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
// 去硬编码：MySQL 连接/测试库/服务端口均可用环境变量覆盖（默认值兼容本机 docker）
const MYSQL_BIN = process.env.MYSQL_BIN || 'mysql';
const MYSQL_HOST = process.env.MYSQL_HOST || '127.0.0.1';
const MYSQL_PORT = process.env.MYSQL_PORT || '3306';
const MYSQL_USER = process.env.MYSQL_USER || 'root';
const MYSQL_PASSWORD = process.env.MYSQL_PASSWORD || 'root';
const TEST_DB = process.env.MYSQL_TEST_DATABASE || 'erp_test';
const PORT = +(process.env.TEST_PORT || 8090);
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
	// --default-character-set=utf8mb4：客户端默认 latin1 时中文会乱码入库/回显
	const args = [`-h${MYSQL_HOST}`, `-P${MYSQL_PORT}`, `-u${MYSQL_USER}`, `-p${MYSQL_PASSWORD}`, '--default-character-set=utf8mb4', ...(db ? [db] : []), '-e', sql];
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
	mysql(`DROP DATABASE IF EXISTS ${TEST_DB};`);
	mysql(`CREATE DATABASE ${TEST_DB} DEFAULT CHARSET utf8mb4 COLLATE utf8mb4_unicode_ci;`);
	const migDir = path.join(repoRoot, 'backend', 'migrations');
	for (const f of fs.readdirSync(migDir).sort()) {
		if (!f.endsWith('.sql')) continue;
		mysql(fs.readFileSync(path.join(migDir, f), 'utf8'), TEST_DB);
	}

	// ---- 起 api-server ----
	const server = spawn('node', ['api-server.js'], {
		cwd: devDir,
		env: { ...process.env, PORT: String(PORT), MYSQL_DATABASE: TEST_DB, MYSQL_HOST, MYSQL_USER, MYSQL_PASSWORD },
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
		// 失败路径清理：子进程与测试库不留残留
		server.kill('SIGTERM');
		mysql(`DROP DATABASE IF EXISTS ${TEST_DB};`);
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
		check('重名新增被拒', r.status === 400 && r.data.error === '单位 测试单位 已存在', r.data);
		r = await api('PUT', '/api/units/1', { name: 'g' });
		check('系统内置单位不可改 403', r.status === 403, r);
		r = await api('PUT', `/api/units/${customId}`, { name: '测试单位改', alias: 'T2' });
		check('手动单位可修改', r.status === 200);
		r = await api('PUT', `/api/units/${customId}`, { name: '测试单位改' });
		check('别名留空默认等于名称', r.status === 200 && r.data.alias === '测试单位改', r.data);
		r = await api('DELETE', `/api/units/${customId}`);
		check('手动单位可删除', r.status === 204);
		r = await api('POST', '/api/units/import', { items: [{ name: '导入甲', alias: 'a' }, { name: '导入甲', alias: 'a' }, { name: '导入乙', alias: 'b' }] });
		check('单位导入：2 成功 1 重复失败', r.status === 200 && r.data.created === 2 && r.data.failed.length === 1, r.data);
		check('导入失败文案含「单位已存在」', r.data.failed[0]?.reason === '单位已存在', r.data?.failed);
		// 别名默认：导入行不填别名 → 落库别名=名称
		r = await api('POST', '/api/units/import', { items: [{ name: '导入无别名', alias: '' }] });
		check('导入别名留空成功', r.status === 200 && r.data.created === 1, r.data);
		const noAlias = (await api('GET', '/api/units')).data.find((u) => u.name === '导入无别名');
		check('导入别名默认=名称', noAlias?.alias === '导入无别名', noAlias);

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
		// 商品只能挂三级分类：以测孙（level 3）为挂载点
		const cat3 = sun.id;
		// 计数单位 fixture（种子仅计重单位，计数单位需自建）
		mysql("INSERT INTO units (name, unit_type, source, alias) VALUES ('测试个', 'count', 'custom', '测试个'), ('测试箱', 'count', 'custom', '测试箱');", TEST_DB);
		r = await api('POST', '/api/products', { name: '测试计重品', category_id: cat3, product_type: 'weight', unit: 'kg' });
		check('新增计重商品成功', r.status === 200 && r.data.product_type === 'weight', r.data);
		check('商品编码自增起始 SP0000000001', r.data.code === 'SP0000000001', r.data);
		const prodId = r.data.id;
		r = await api('POST', '/api/products', { name: '测试计重品', category_id: cat3, product_type: 'weight' });
		check('同分类重名商品被拒', r.status === 400);
		r = await api('POST', '/api/products', { name: '类型不匹配', category_id: cat3, product_type: 'weight', unit: '测试个' });
		check('单位与类型不匹配被拒', r.status === 400);
		r = await api('POST', '/api/products', { name: '不存在单位', category_id: cat3, product_type: 'count', unit: '火星单位' });
		check('不存在的单位被拒', r.status === 400);
		r = await api('POST', '/api/products', { name: '测试计数品', category_id: cat3, product_type: 'count', unit: '测试个' });
		check('新增计数商品成功', r.status === 200 && r.data.product_type === 'count');
		check('商品编码递增 SP0000000002', r.data.code === 'SP0000000002', r.data);
		r = await api('GET', `/api/products?category_id=${gen.id}`);
		check('按分类过滤正确', r.status === 200 && r.data.length === 2 && r.data.every((x) => x.category_id === cat3), r.data);
		r = await api('GET', '/api/products?q=测试');
		check('搜索命中 2 条', r.status === 200 && r.data.length === 2, r.data?.length);
		r = await api('POST', '/api/products', { name: '别名商品', category_id: cat3, product_type: 'weight', unit: 'kg' });
		check('第二条计重商品创建成功', r.status === 200);
		r = await api('PUT', `/api/products/${prodId}`, { name: '别名商品', category_id: cat3, unit: 'kg' });
		check('编辑重名被拒', r.status === 400);
		r = await api('PUT', `/api/products/${prodId}`, { name: '计重品改名', category_id: cat3, unit: 'kg' });
		check('商品编辑成功', r.status === 200 && r.data.name === '计重品改名', r.data);
		r = await api('PUT', `/api/products/${prodId}`, { name: '计重品改名', category_id: cat3, unit: '测试个' });
		check('编辑单位不匹配被拒', r.status === 400);
		r = await api('POST', '/api/products', { name: '无单位商品', category_id: cat3, product_type: 'count' });
		check('缺基本单位创建被拒', r.status === 400);
		r = await api('PUT', `/api/products/${prodId}`, { name: '计重品改名', category_id: cat3 });
		check('缺基本单位编辑被拒', r.status === 400);
		r = await api('GET', `/api/products/${prodId}`);
		check('按 id 读取商品', r.status === 200 && r.data.code === 'SP0000000001');
		r = await api('POST', '/api/products', {
			name: '多条码商品',
			category_id: cat3,
			product_type: 'count',
			unit: '测试个',
			barcode: 'BC001',
			barcodes: ['BC002', 'BC003']
		});
		check('一品多条码创建成功', r.status === 200 && r.data.barcode === 'BC001' && r.data.extra_count === 2, r.data);
		r = await api('POST', '/api/products', { name: '条码撞车', category_id: cat3, product_type: 'count', barcode: 'BC001' });
		check('条码全局唯一被拒', r.status === 400);
		r = await api('GET', '/api/products?q=BC003');
		check('附加条码可搜到', r.status === 200 && r.data.length === 1 && r.data[0].name === '多条码商品', r.data);
		const multiId = r.data[0].id;
		r = await api('GET', `/api/products/${multiId}`);
		check('按 id 回读全部条码', r.status === 200 && r.data.barcodes.join(',') === 'BC001,BC002,BC003', r.data);
		r = await api('PUT', `/api/products/${multiId}`, { name: '多条码商品改', category_id: cat3, unit: '测试个', barcode: '', barcodes: ['BC009'] });
		check('编辑后条码整体替换', r.status === 200 && r.data.barcode === 'BC009' && r.data.extra_count === 0, r.data);
		r = await api('POST', '/api/products', { name: '待删除商品', category_id: cat3, product_type: 'count', unit: '测试个' });
		const delId = r.data.id;
		r = await api('DELETE', `/api/products/${delId}`);
		check('删除商品成功', r.status === 204);
		r = await api('GET', `/api/products/${delId}`);
		check('删除后读取 404', r.status === 404);
		r = await api('POST', '/api/products', { name: '引用单位品', category_id: cat3, product_type: 'count', unit: '测试个' });
		check('创建引用单位商品', r.status === 200);
		const geUnit = (await api('GET', '/api/units')).data.find((u) => u.name === '测试个');
		r = await api('DELETE', `/api/units/${geUnit.id}`);
		check('被商品引用的单位不可删', r.status === 400);

		// 字段长度校验（对应列 VARCHAR(128)/VARCHAR(64)，码点口径，超长 400 而非 1406→500）
		r = await api('POST', '/api/products', { name: '长'.repeat(129), category_id: cat3, product_type: 'count', unit: '测试个' });
		check('商品名称超长 400', r.status === 400 && r.data.error === '商品名称最长 128 位', r.data);
		r = await api('POST', '/api/products', { name: '条码商品甲', category_id: cat3, product_type: 'count', unit: '测试个', barcode: '1'.repeat(65) });
		check('条码超长 400', r.status === 400 && r.data.error === '条码最长 64 位', r.data);
		r = await api('POST', '/api/products', { name: '规格商品甲', category_id: cat3, product_type: 'count', unit: '测试个', spec: '规'.repeat(129) });
		check('规格超长 400', r.status === 400 && r.data.error === '规格最长 128 位', r.data);

		r = await api('GET', '/api/units/convert?from=kg&to=g&qty=2');
		check('计重换算 kg→g', r.status === 200 && r.data.result === 2000, r.data);
		r = await api('GET', '/api/units/convert?from=' + encodeURIComponent('个') + '&to=' + encodeURIComponent('测试个'));
		check('计数单位转换被拒 400', r.status === 400, r.data);
		r = await api('GET', '/api/units/convert?from=kg&to=g&qty=abc');
		check('qty 非数字 422', r.status === 422, r.data);

		// ---- 多单位转换链 ----
		r = await api('POST', '/api/products', {
			name: '多单位品', category_id: cat3, product_type: 'count', unit: '测试个',
			multi_unit: true, units: [{ to_unit: '测试箱', qty: 12 }],
		});
		check('合法多单位链创建 200', r.status === 200, r.data);
		r = await api('POST', '/api/products', {
			name: '计重链品', category_id: cat3, product_type: 'weight', unit: 'kg',
			multi_unit: true, units: [{ to_unit: 'g', qty: 1 }],
		});
		check('计重→计重链被拒 400', r.status === 400, r.data);

		// ---- 无穷值穿透（M6）：JSON.stringify(Infinity) 产出 "null"，须以裸 JSON 文本发送 1e400 ----
		const postInf = (jsonBody) => fetch(BASE + '/api/products', {
			method: 'POST',
			headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
			body: jsonBody,
		}).then(async (res) => ({ status: res.status, data: await res.json().catch(() => null) }));
		r = await postInf(`{"name":"无穷毛重商品","category_id":${cat3},"product_type":"weight","unit":"kg","multi_unit":true,"units":[{"to_unit":"测试个","gross_weight":1e400}]}`);
		check('毛重无穷值 400', r.status === 400 && r.data?.error === '毛重须为有限数值', r.data);
		r = await postInf(`{"name":"无穷倍数商品","category_id":${cat3},"product_type":"count","unit":"测试个","multi_unit":true,"units":[{"to_unit":"测试箱","qty":1e400}]}`);
		check('数量倍数无穷值 400', r.status === 400 && r.data?.error === '第 1 级转换的数量倍数须为有限数值', r.data);
		r = await api('GET', '/api/units/convert?from=kg&to=g&qty=inf');
		check('convert qty 无穷 422', r.status === 422 && r.data.error === 'qty 必须为数字', r);

		// ---- H2：被多单位链引用的单位删除/改名 → 400（原 1452→500） ----
		r = await api('POST', '/api/units', { name: '链单甲', alias: '' });
		check('建链单位甲', r.status === 200, r.data);
		const chainAId = r.data.id;
		r = await api('POST', '/api/units', { name: '链单乙', alias: '' });
		check('建链单位乙', r.status === 200, r.data);
		const chainBId = r.data.id;
		r = await api('POST', '/api/products', { name: '链单品', category_id: cat3, product_type: 'count', unit: '链单甲', multi_unit: true, units: [{ to_unit: '链单乙', qty: 1 }] });
		check('建链商品', r.status === 200, r.data);
		r = await api('DELETE', `/api/units/${chainBId}`);
		check('删除链中单位 400', r.status === 400 && (r.data.error || '').includes('多单位链引用'), r.data);
		r = await api('PUT', `/api/units/${chainAId}`, { name: '链单甲改', alias: '' });
		check('改名链中基本单位 400', r.status === 400 && (r.data.error || '').includes('多单位链引用'), r.data);

		// ---- 分页 ----
		r = await api('GET', '/api/products?page=1&page_size=2');
		check('分页响应形状 {items,total,page,page_size}',
			r.status === 200 && Array.isArray(r.data.items) && r.data.items.length === 2 && r.data.total >= 4 && r.data.page === 1 && r.data.page_size === 2, r.data);
		r = await api('GET', '/api/products?page_size=10.0');
		check('page_size 非严格整数 400', r.status === 400, r.data);

		// ---- LIKE 通配符转义 ----
		r = await api('POST', '/api/products', { name: '百分%商品', category_id: cat3, product_type: 'count', unit: '测试个' });
		check('含 % 商品名创建成功', r.status === 200, r.data);
		r = await api('GET', '/api/products?q=' + encodeURIComponent('百分%'));
		check('搜 % 按字面命中', r.status === 200 && r.data.length === 1 && r.data[0].name === '百分%商品', r.data?.map?.((x) => x.name));
		r = await api('GET', '/api/products?q=' + encodeURIComponent('百分商'));
		check('搜「百分商」不误中「百分%商品」', r.status === 200 && r.data.length === 0, r.data?.map?.((x) => x.name));

		// ---- token 吊销：改密后旧 token 失效 ----
		r = await api('POST', '/api/users', { username: 'rev1', password: '123456', display_name: '吊销测试' });
		check('创建吊销测试用户', r.status === 200, r.data);
		const revId = r.data.id;
		r = await api('POST', '/api/auth/login', { username: 'rev1', password: '123456' }, false);
		check('吊销测试用户登录成功', r.status === 200 && !!r.data.token, r.data);
		const revToken = r.data.token;
		r = await api('PUT', `/api/users/${revId}`, { password: '654321' });
		check('修改密码成功', r.status === 200, r.data);
		const savedToken = token;
		token = revToken;
		r = await api('GET', '/api/auth/me');
		check('改密后旧 token 401', r.status === 401, r);
		token = savedToken;

		// ---- RBAC：无权限 403 / own 范围只见本人 ----
		// bcrypt('123456') 固定哈希（bcryptjs 生成，$2a$ 前缀兼容）
		const PW_HASH = '$2a$10$d3083AgCCN2FWWB.OmOnX.5bP/lFDPkTCJQEQH7NHtZVGbE34xO/m';
		mysql(`INSERT INTO roles (code, name) VALUES ('t_own', '测试自有范围'), ('t_none', '测试无数据范围');
		 INSERT INTO role_permissions (role_id, permission_id)
		   SELECT r.id, p.id FROM roles r JOIN permissions p
		     ON p.code IN ('menu:units', 'btn:units:create', 'data:units:own') WHERE r.code = 't_own';
		 INSERT INTO role_permissions (role_id, permission_id)
		   SELECT r.id, p.id FROM roles r JOIN permissions p
		     ON p.code IN ('menu:units', 'btn:units:create') WHERE r.code = 't_none';
		 INSERT INTO users (username, password_hash, display_name) VALUES ('t_own_u', '${PW_HASH}', '自有范围用户'), ('t_none_u', '${PW_HASH}', '无范围用户');
		 INSERT INTO user_roles (user_id, role_id) SELECT u.id, r.id FROM users u JOIN roles r ON u.username = 't_own_u' AND r.code = 't_own';
		 INSERT INTO user_roles (user_id, role_id) SELECT u.id, r.id FROM users u JOIN roles r ON u.username = 't_none_u' AND r.code = 't_none';`, TEST_DB);
		const ownTok = (await api('POST', '/api/auth/login', { username: 't_own_u', password: '123456' }, false)).data.token;
		const noneTok = (await api('POST', '/api/auth/login', { username: 't_none_u', password: '123456' }, false)).data.token;
		// own 用户创建单位 → 只见本人创建
		token = ownTok;
		r = await api('POST', '/api/units', { name: '自有范围单位' });
		check('own 用户可创建单位', r.status === 200, r.data);
		r = await api('GET', '/api/units');
		check('own 范围只见本人创建', r.status === 200 && r.data.length === 1 && r.data[0].name === '自有范围单位', r.data?.map?.((x) => x.name));
		// 无数据范围用户：列表为空
		token = noneTok;
		r = await api('GET', '/api/units');
		check('none 范围列表为空', r.status === 200 && r.data.length === 0, r.data);
		// 无权限：创建角色 403
		r = await api('POST', '/api/roles', { code: 'x1', name: 'x' });
		check('无角色创建权限 403', r.status === 403, r);
		// 恢复 admin token
		token = savedToken;

		// ---- 用户 ----
		r = await api('POST', '/api/users', { username: 'u1', password: '123456', display_name: '用户一', role_ids: [1] });
		check('新增用户成功', r.status === 200);
		const u1 = r.data.id;
		r = await api('GET', '/api/users');
		check('用户列表含角色码', r.status === 200 && r.data.find((u) => u.id === u1)?.roles?.includes('admin'), r.data?.map?.((u) => u.username));
		r = await api('PUT', `/api/users/${u1}`, { display_name: '用户一改' });
		check('修改显示名成功', r.status === 200);
		r = await api('PUT', '/api/users/1', { role_ids: [] });
		check('不能取消自己的管理员角色 400', r.status === 400, r.data);
		r = await api('POST', '/api/users/import', { items: [{ username: 'u2', password: '123456', display_name: '用户二', role: '' }] });
		check('用户导入 1 条成功', r.status === 200 && r.data.created === 1, r.data);
		r = await api('POST', '/api/users/import', { items: [{ username: '密码码点', password: '密'.repeat(25) }] });
		check('导入 CJK 25 字密码成功（码点口径）', r.status === 200 && r.data.created === 1, r.data);

		// ---- 文案对齐 Rust（M9a）----
		r = await api('POST', '/api/categories', { name: '四级分类', parent_id: cat3 });
		check('三级下建分类文案', r.status === 400 && r.data.error === '最多支持三级分类', r.data);
		r = await api('POST', '/api/roles', { code: 'admin', name: 'x' });
		check('角色重名文案', r.status === 400 && r.data.error === '角色编码 admin 已存在', r.data);
		const meR = await api('GET', '/api/auth/me');
		r = await api('DELETE', `/api/users/${meR.data.id}`);
		check('删自己文案', r.status === 400 && r.data.error === '不能删除自己', r.data);
		r = await api('POST', '/api/users/import', { items: [{ username: 'admin', password: '123456' }] });
		check('导入重复行文案', r.status === 200 && r.data.failed[0]?.reason === '用户名已存在', r.data);

		// ---- 类型/解析分叉（M9b）：非字符串字段 422（对齐 serde）、损坏 JSON 422、page_size 接受前导 + ----
		r = await api('POST', '/api/products', { name: 123, category_id: cat3, product_type: 'count', unit: '测试个' });
		check('非字符串 name 422', r.status === 422, r);
		r = await api('POST', '/api/users', { username: 123, password: '123456' });
		check('非字符串 username 422', r.status === 422, r);
		r = await api('POST', '/api/roles', { code: 123, name: 'x' });
		check('非字符串 code 422', r.status === 422, r);
		r = await api('POST', '/api/categories', { name: 456 });
		check('非字符串分类名 422', r.status === 422, r);
		// 损坏 JSON（api() 助手会 stringify，需裸 fetch）：
		{
			const res = await fetch(BASE + '/api/products', { method: 'POST', headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` }, body: '{"name":' });
			check('损坏 JSON 422', res.status === 422);
		}
		r = await api('GET', '/api/units?page_size=+5');
		check('page_size 接受 +5', r.status === 200 && (r.data.items ?? r.data).length <= 5, r);
		// %2B 编码的字面 +（URLSearchParams 不解码为空格）：对齐 Rust i64::parse 接受前导 +
		r = await api('GET', '/api/units?page_size=%2B5');
		check('page_size 接受 %2B5', r.status === 200 && (r.data.items ?? r.data).length <= 5, r);

		// ---- 角色 / 权限 ----
		r = await api('GET', '/api/roles');
		check('角色含 admin', r.status === 200 && r.data.some((x) => x.code === 'admin'));
		r = await api('GET', '/api/permissions');
		check('权限种子 ≥42 条', r.status === 200 && r.data.length >= 42, r.data?.length);
		// admin 角色不可配置权限（403），用自建角色验证保存/回读
		r = await api('POST', '/api/roles', { code: 't_perm', name: '权限测试角色' });
		check('创建权限测试角色', r.status === 200, r.data);
		const tPermRole = r.data.id;
		r = await api('PUT', `/api/roles/${tPermRole}/permissions`, { states: { 'menu:dashboard': 'allow' } });
		check('保存角色权限成功', r.status === 200, r.data);
		r = await api('GET', `/api/roles/${tPermRole}/permissions`);
		check('角色权限回读一致', r.status === 200 && r.data['menu:dashboard'] === 'allow', r.data);

		// ---- 404 ----
		r = await api('GET', '/api/nope');
		check('未知路由 404', r.status === 404);
	} finally {
		server.kill('SIGTERM');
		mysql(`DROP DATABASE IF EXISTS ${TEST_DB};`);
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
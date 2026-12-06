// 前端解析逻辑自动化测试（无测试框架依赖，node 直接跑）
// 覆盖 unitsImport.parseUnitRows 的核心分支；$lib 别名通过临时符号链接解析。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const frontendRoot = path.resolve(here, '..');
const libDir = path.join(frontendRoot, 'src', 'lib');
const linkPath = path.join(frontendRoot, 'node_modules', '$lib');

let pass = 0;
let fail = 0;
function check(name, cond) {
	if (cond) {
		pass++;
		console.log(`PASS ${name}`);
	} else {
		fail++;
		console.log(`FAIL ${name}`);
	}
}

// 建 $lib 符号链接（已存在则跳过），测试完清理
const createdLink = !fs.existsSync(linkPath);
if (createdLink) fs.symlinkSync(libDir, linkPath, 'dir');

try {
	const { parseUnitRows } = await import(path.join(libDir, 'unitsImport.js'));

	// 1. 中文表头正常解析
	let r = parseUnitRows(
		[
			['名称', '别名'],
			['米', 'm'],
			['公斤', 'kg'],
		],
		new Set()
	);
	check('中文表头解析出 2 条', r.items.length === 2 && r.items[0].name === '米' && r.items[0].alias === 'm');
	check('无错误/警告', r.errors.length === 0 && r.warnings.length === 0);

	// 2. 英文表头别名
	r = parseUnitRows(
		[
			['name', 'alias'],
			['box', 'CTN'],
		],
		new Set()
	);
	check('英文表头 name/alias 可识别', r.items.length === 1 && r.items[0].name === 'box');

	// 3. 名称缺失 → error + problem
	r = parseUnitRows(
		[
			['名称', '别名'],
			['', 'm'],
		],
		new Set()
	);
	check('名称缺失计入 errors/problems', r.items.length === 0 && r.errors.length === 1 && r.problems.length === 1);

	// 4. 文件内重复
	r = parseUnitRows(
		[
			['名称', '别名'],
			['米', 'm'],
			['米', 'm2'],
		],
		new Set()
	);
	check('文件内重复计入 errors', r.items.length === 1 && r.errors.length === 1);

	// 5. 库内已存在 → warning（仍可导入但提示跳过）
	r = parseUnitRows(
		[
			['名称', '别名'],
			['米', 'm'],
		],
		new Set(['米'])
	);
	check('已存在计入 warnings', r.warnings.length === 1 && r.items.length === 1);

	// 6. 空文件
	r = parseUnitRows([], new Set());
	check('空文件返回空结果', r.items.length === 0 && r.errors.length === 0);
} catch (e) {
	fail++;
	console.log('FAIL 解析模块加载/执行异常:', e.message);
} finally {
	if (createdLink) {
		try {
			fs.unlinkSync(linkPath);
		} catch {}
	}
}

console.log(`\nparse suite: ${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
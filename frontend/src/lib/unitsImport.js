import { readSheetRows } from '$lib/importCommon.js';

// 单位行解析：必填名称、文件内重复、库内已存在
export function parseUnitRows(rows, existing = new Set()) {
	const out = { items: [], errors: [], warnings: [], problems: [] };
	if (!rows || !rows.length) return out;

	let nameIdx = 0;
	let aliasIdx = 1;
	let start = 0;
	const head = (rows[0] || []).map((c) => String(c).trim());
	const ni = head.findIndex((h) => h === '名称' || h.toLowerCase() === 'name');
	if (ni >= 0) {
		nameIdx = ni;
		const ai = head.findIndex((h) => h === '别名' || h.toLowerCase() === 'alias');
		aliasIdx = ai >= 0 ? ai : 1;
		start = 1;
	}

	const seenInFile = new Map();
	for (let i = start; i < rows.length; i++) {
		const r = rows[i] || [];
		const name = String(r[nameIdx] ?? '').trim();
		const alias = String(r[aliasIdx] ?? '').trim();
		const hasAny = r.some((c) => String(c ?? '').trim() !== '');
		const cols = [name, alias];
		if (!name) {
			if (hasAny) {
				const msg = `第 ${i + 1} 行：名称（必填）未填写`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
			}
			continue;
		}
		// 文件内/库内重复均按大小写不敏感判定（对齐后端 to_lowercase 去重与 ci 唯一键）；
		// existing 由调用方以小写构建
		const lname = name.toLowerCase();
		if (seenInFile.has(lname)) {
			const msg = `第 ${i + 1} 行：名称「${name}」与第 ${seenInFile.get(lname)} 行重复`;
			out.errors.push(msg);
			out.problems.push({ rowNo: i + 1, cols, reason: msg });
			continue;
		}
		seenInFile.set(lname, i + 1);
		if (existing.has(lname)) {
			const msg = `第 ${i + 1} 行：「${name}」已存在，导入时将跳过`;
			out.warnings.push(msg);
			out.problems.push({ rowNo: i + 1, cols, reason: msg });
		}
		out.items.push({ name, alias });
	}
	return out;
}

export async function readUnitRows(file) {
	return readSheetRows(file);
}

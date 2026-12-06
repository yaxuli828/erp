// 单位导入 Excel 解析：表头识别（名称/别名）+ 行校验
export function parseUnitRows(rows, existing = new Set()) {
	const out = { items: [], errors: [], warnings: [] };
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

	const seenInFile = new Map(); // name -> 首次出现行号
	for (let i = start; i < rows.length; i++) {
		const r = rows[i] || [];
		const name = String(r[nameIdx] ?? '').trim();
		const alias = String(r[aliasIdx] ?? '').trim();
		const hasAny = r.some((c) => String(c ?? '').trim() !== '');
		if (!name) {
			if (hasAny) out.errors.push(`第 ${i + 1} 行：名称（必填）未填写`);
			continue;
		}
		if (seenInFile.has(name)) {
			out.errors.push(`第 ${i + 1} 行：名称「${name}」与第 ${seenInFile.get(name)} 行重复`);
			continue;
		}
		seenInFile.set(name, i + 1);
		if (existing.has(name)) {
			out.warnings.push(`第 ${i + 1} 行：「${name}」已存在，导入时将跳过`);
		}
		out.items.push({ name, alias });
	}
	return out;
}

// 读取 Excel/CSV 文件并解析为 {items, errors, warnings}
export async function parseUnitFile(file, existing = new Set()) {
	const buf = await file.arrayBuffer();
	const XLSX = await import('xlsx');
	const wb = XLSX.read(buf, { type: 'array' });
	const ws = wb.Sheets[wb.SheetNames[0]];
	const rows = XLSX.utils.sheet_to_json(ws, { header: 1, defval: '' });
	return parseUnitRows(rows, existing);
}

// 生成并下载导入模板（名称/别名表头 + 示例行）
export async function downloadUnitTemplate() {
	const XLSX = await import('xlsx');
	const ws = XLSX.utils.aoa_to_sheet([
		['名称', '别名'],
		['米', 'm'],
		['公斤', 'kg']
	]);
	const wb = XLSX.utils.book_new();
	XLSX.utils.book_append_sheet(wb, ws, '单位导入');
	const buf = XLSX.write(wb, { type: 'array', bookType: 'xlsx' });
	const blob = new Blob([buf], {
		type: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'
	});
	const url = URL.createObjectURL(blob);
	const a = document.createElement('a');
	a.href = url;
	a.download = '单位导入模板.xlsx';
	a.click();
	URL.revokeObjectURL(url);
}

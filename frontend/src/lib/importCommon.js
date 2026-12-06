// 导入公共能力：读表、模板下载、问题数据下载
export async function readSheetRows(file) {
	const buf = await file.arrayBuffer();
	const XLSX = await import('xlsx');
	const wb = XLSX.read(buf, { type: 'array' });
	const ws = wb.Sheets[wb.SheetNames[0]];
	return XLSX.utils.sheet_to_json(ws, { header: 1, defval: '' });
}

function downloadBlob(buf, filename) {
	const blob = new Blob([buf], {
		type: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'
	});
	const url = URL.createObjectURL(blob);
	const a = document.createElement('a');
	a.href = url;
	a.download = filename;
	a.click();
	URL.revokeObjectURL(url);
}

// 下载导入模板：表头 + 示例行
export async function downloadTemplate(headers, example, filename, sheetName = '导入') {
	const XLSX = await import('xlsx');
	const ws = XLSX.utils.aoa_to_sheet([headers, ...example]);
	const wb = XLSX.utils.book_new();
	XLSX.utils.book_append_sheet(wb, ws, sheetName);
	downloadBlob(XLSX.write(wb, { type: 'array', bookType: 'xlsx' }), filename);
}

// 下载问题数据：原表头 + 末列失败原因；problems: [{cols, reason}]
export async function downloadProblemFile(headers, problems, filename) {
	const XLSX = await import('xlsx');
	const aoa = [[...headers, '失败原因'], ...problems.map((p) => [...p.cols, p.reason])];
	const ws = XLSX.utils.aoa_to_sheet(aoa);
	const wb = XLSX.utils.book_new();
	XLSX.utils.book_append_sheet(wb, ws, '问题数据');
	downloadBlob(XLSX.write(wb, { type: 'array', bookType: 'xlsx' }), filename);
}

// 表头定位：按名称列关键字
export function locateHeaders(rows, nameKeys) {
	const head = (rows[0] || []).map((c) => String(c).trim().toLowerCase());
	let nameIdx = -1;
	for (const k of nameKeys) {
		nameIdx = head.findIndex((h) => h === k || h.includes(k));
		if (nameIdx >= 0) break;
	}
	return { head, nameIdx };
}
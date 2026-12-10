<script>
	// 通用导入弹窗：拖拽/选择文件 → 解析校验 → 预览计数 → 提交 → 失败可下载问题数据
	import { readSheetRows, downloadTemplate, downloadProblemFile } from '$lib/importCommon.js';
	import { API_TIMEOUT_MS } from '$lib/api.js';

	let {
		title = '导入',
		headers = [], // 模板表头
		example = [], // 模板示例行
		templateName = '导入模板.xlsx',
		problemName = '问题数据.xlsx',
		existing = new Set(), // 已存在键集合（页面自定义）
		validate, // (rows, existing) => {items, errors, warnings, problems:[{rowNo, cols, reason}]}
		submit, // (items, opts) => Promise<{created, failed:[{row, cols, reason}]}>；opts 透传给 api()（导入用大超时）
		onclose
	} = $props();

	let drag = $state(false);
	let fileName = $state('');
	let items = $state([]);
	let errors = $state([]);
	let warnings = $state([]);
	let problems = $state([]);
	let failed = $state([]);
	let created = $state(0);
	let importing = $state(false);
	let toast = $state('');
	let toastTimer = null;

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	function reset() {
		// 递增序号：使仍在解析中的旧文件结果过期（否则解析完成时 seq===fileSeq 仍会覆盖新文件结果）
		fileSeq++;
		fileName = '';
		items = [];
		errors = [];
		warnings = [];
		problems = [];
		failed = [];
		created = 0;
	}

	// 文件解析请求序号：快速连续拖入多个文件时，只采纳最新一次解析结果，丢弃过期响应
	let fileSeq = 0;

	async function handleFile(file) {
		if (!file) return;
		if (!/\.(xlsx|xls|csv)$/i.test(file.name)) {
			showToast('仅支持 .xlsx / .xls / .csv 文件');
			return;
		}
		const seq = ++fileSeq;
		fileName = file.name;
		try {
			const rows = await readSheetRows(file);
			// 解析期间又拖入了新文件：本次结果已过期，丢弃
			if (seq !== fileSeq) return;
			// 表头校验：空文件、或首列表头与模板不符 → 判为格式错误，不计入可成功数
			if (!rows.length) {
				showToast('文件为空，请按模板填写后上传');
				reset();
				return;
			}
			// 表头校验：必须包含模板全部表头（顺序不限），否则判为格式错误/用错模板
			// 别名范围与各页解析函数一致：名称↔name、别名↔alias
			const head = (rows[0] || []).map((c) => String(c).trim().toLowerCase());
			const tokens = (h) => {
				const x = String(h).trim().toLowerCase();
				if (x === '名称') return ['名称', 'name'];
				if (x === '别名') return ['别名', 'alias'];
				return [x];
			};
			const missing = headers.filter((h) => !tokens(h).some((t) => head.includes(t)));
			if (missing.length) {
				items = [];
				errors = [];
				warnings = [];
				problems = [
					{
						rowNo: 1,
						cols: (rows[0] || []).map((c) => String(c)),
						reason: `文件表头不匹配：缺少「${missing.join('、')}」，请下载模板核对`,
					},
				];
				failed = [];
				created = 0;
				return;
			}
			const r = validate(rows, existing);
			items = r.items;
			errors = r.errors;
			warnings = r.warnings;
			problems = r.problems;
			failed = [];
			created = 0;
		} catch (e) {
			if (seq !== fileSeq) return;
			showToast('文件解析失败：' + (e.message || e));
			reset();
		}
	}

	function onDrop(e) {
		drag = false;
		handleFile(e.dataTransfer?.files?.[0]);
	}

	async function confirmSubmit() {
		if (!items.length) return;
		importing = true;
		try {
			// 导入在后端为整体事务，大批量行数耗时可能超过默认 15s：
			// 放宽到 4 倍默认超时，避免误判超时后用户重提造成重复导入回显
			const r = await submit(items, { timeout: API_TIMEOUT_MS * 4 });
			if (!r.failed.length) {
				showToast(`导入成功：共 ${r.created} 条`);
				onclose?.();
			} else {
				failed = r.failed;
				created = r.created;
				showToast(`导入完成：成功 ${r.created} 条，失败 ${r.failed.length} 条`);
			}
		} catch (e) {
			showToast(e.message);
		} finally {
			importing = false;
		}
	}

	const failRows = $derived(failed.length ? failed : problems);
	const totalPre = $derived(items.length + errors.length);
	const okPre = $derived(Math.max(0, items.length - warnings.length));
	const badPre = $derived(errors.length + warnings.length);
</script>

<!-- overlay 层拦 dragover/drop：弹窗打开时覆盖全屏，文件拖到 dropzone 以外区域
     （弹窗头部/背景）若放行会被浏览器默认行为劫持——导航到 file:// 或触发下载，SPA 状态全丢。
     dropzone 自身的 drop 处理在先（target 阶段），冒泡到此处仅做 preventDefault，互不影响 -->
<div
	class="overlay"
	onclick={() => onclose?.()}
	ondragover={(e) => e.preventDefault()}
	ondrop={(e) => e.preventDefault()}
>
	<div class="modal import-modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
		{#if toast}<div class="imp-toast" role="alert">{toast}</div>{/if}
		<div class="modal-head">
			<h2>{title}</h2>
			<button type="button" class="modal-close" onclick={() => onclose?.()} aria-label="关闭" title="关闭">
				<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
					<line x1="6" y1="6" x2="18" y2="18" /><line x1="18" y1="6" x2="6" y2="18" />
				</svg>
			</button>
		</div>

		<div
			class="dropzone"
			class:drag
			onclick={() => document.querySelector('.import-modal input[type=file]')?.click()}
			ondragover={(e) => { e.preventDefault(); drag = true; }}
			ondragleave={() => (drag = false)}
			ondrop={onDrop}
		>
			{#if fileName}
				<p class="muted">已选择：{fileName}</p>
			{:else}
				<p>拖拽 Excel 文件到此处</p>
				<p class="muted">支持 .xlsx / .xls / .csv，首行表头：{headers.join('、')}</p>
			{/if}
			<div class="dz-actions">
				{#if fileName}
					<button type="button" onclick={(e) => { e.stopPropagation(); reset(); }}>重选文件</button>
				{:else}
					<button type="button" onclick={(e) => { e.stopPropagation(); document.querySelector('.import-modal input[type=file]')?.click(); }}>选择文件</button>
				{/if}
				<button type="button" class="tpl-btn" onclick={(e) => { e.stopPropagation(); downloadTemplate(headers, example, templateName); }}>下载导入模板</button>
			</div>

			<input type="file" accept=".xlsx,.xls,.csv" style="display:none" onchange={(e) => handleFile(e.target.files?.[0])} />
		</div>

		{#if fileName}
			<div class="import-preview">
				<div class="preview-line">
					{#if failed.length}
						<span class="cb-title">导入结果：共 {items.length} 条，成功 {created} 条，失败 {failed.length} 条</span>
					{:else}
						<span class="cb-title">预览：共 {totalPre} 条，可成功 {okPre} 条，失败 {badPre} 条</span>
					{/if}
					{#if failRows.length}
						<button type="button" class="tpl-btn" onclick={() => downloadProblemFile(headers, failRows, problemName)}>下载失败数据</button>
					{/if}
				</div>
			</div>
		{/if}

		<div class="actions import-actions">
			<button type="button" onclick={() => onclose?.()}>关闭</button>
			<button type="button" class="primary" disabled={importing || !items.length} onclick={confirmSubmit}>
				{importing ? '导入中…' : `提交导入（${items.length} 条）`}
			</button>
		</div>
	</div>
</div>



<style>
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.import-modal { width: 640px; max-width: 94vw; max-height: 86vh; display: flex; flex-direction: column; overflow-y: auto; }
	.modal-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.9rem; }
	.modal-head h2 { font-size: 1rem; margin: 0; }
	.modal-close { background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: flex; }
	.modal-close:hover { color: #333; }
	.dropzone { border: 2px dashed #d9d9d9; border-radius: 8px; padding: 1.4rem 1rem; text-align: center; cursor: pointer; }
	.dropzone.drag { border-color: #1677ff; background: #f0f7ff; }
	.dropzone p { margin: 0.2rem 0; font-size: 0.9rem; }
	.dropzone button { margin-top: 0.5rem; padding: 0.3rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #fff; cursor: pointer; }
	.dz-actions { display: flex; gap: 0.5rem; justify-content: center; margin-top: 0.6rem; }
	.dz-actions button { margin-top: 0; }
	.dropzone .tpl-btn { border: 1px solid #1677ff; color: #1677ff; }

	.tpl-btn { padding: 0.3rem 0.8rem; border: 1px solid #1677ff; border-radius: 4px; background: #fff; color: #1677ff; cursor: pointer; }
	.tpl-btn:hover { background: #f0f7ff; }
	.import-preview { margin-top: 0.8rem; }
	.preview-line { display: flex; align-items: center; justify-content: space-between; gap: 0.6rem; }
	.cb-title { font-size: 0.85rem; color: #333; font-weight: 600; }
	.muted { color: #999; font-size: 0.85rem; }
	.import-actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 1rem; }
	.import-actions button { padding: 0.4rem 0.9rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	.import-actions button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	.import-actions button:disabled { opacity: 0.6; cursor: default; }
	.imp-toast { position: absolute; top: 10px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
	.import-modal { position: relative; }
</style>
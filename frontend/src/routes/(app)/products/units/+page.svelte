<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
	import DataTable from '$lib/DataTable.svelte';
	import { parseUnitFile, downloadUnitTemplate, downloadProblemFile } from '$lib/unitsImport.js';

	let list = $state([]);
	let query = $state('');
	let applied = $state('');
	let error = $state('');
	let showForm = $state(false);
	let editId = $state(0);
	let saving = $state(false);
	let form = $state({ name: '', alias: '' });
	let toast = $state('');
	let toastTimer = null;

	// ---- 单位导入 ----
	let showImport = $state(false);
	let importing = $state(false);
	let importDrag = $state(false);
	let importFileName = $state('');
	let importItems = $state([]);
	let importErrors = $state([]);
	let importWarnings = $state([]);
	let importProblems = $state([]);
	let importFailed = $state([]);
	let importResult = $state(null);

	// 列定义：perm 为列级数据权限码；ops 为固定操作列
	const COLUMNS = [
		{ key: 'name', label: '名称', perm: 'data:units:col:name' },
		{ key: 'unit_type', label: '类型', perm: 'data:units:col:unit_type' },
		{ key: 'source', label: '来源', perm: 'data:units:col:source' },
		{ key: 'alias', label: '别名', perm: 'data:units:col:alias' },
		{ key: 'created_by', label: '建立人', perm: 'data:units:col:created_by' },
		{ key: 'created_at', label: '建立时间', perm: 'data:units:col:created_at' },
		{ key: 'updated_by', label: '修改人', perm: 'data:units:col:updated_by' },
		{ key: 'updated_at', label: '最后修改时间', perm: 'data:units:col:updated_at' },
		{ key: 'ops', label: '操作', fixedLast: true }
	];

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	const visible = $derived(
		list.filter((u) => {
			const q = applied.trim();
			if (!q) return true;
			return u.name.includes(q) || (u.alias || '').includes(q);
		})
	);

	function doSearch() {
		applied = query;
		page = 1;
	}

	const PAGE_SIZES = [100, 300, 500, 800];
	let pageSize = $state(100);
	let page = $state(1);
	const pagerOk = $derived(session.can('btn:units:pager'));
	const paged = $derived(pagerOk ? visible.slice((page - 1) * pageSize, page * pageSize) : visible);
	const totalPages = $derived(Math.max(1, Math.ceil(visible.length / pageSize)));

	async function load() {
		try {
			list = await api('/api/units');
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else error = e.message;
		}
	}

	function startCreate() {
		editId = 0;
		form = { name: '', alias: '' };
		showForm = true;
	}

	function startEdit(u) {
		editId = u.id;
		form = { name: u.name, alias: u.alias };
		showForm = true;
	}

	async function save() {
		if (!form.name.trim()) {
			showToast('名称不能为空');
			return;
		}
		saving = true;
		try {
			const body = JSON.stringify({ ...form, name: form.name.trim() });
			if (editId) await api(`/api/units/${editId}`, { method: 'PUT', body });
			else await api('/api/units', { method: 'POST', body });
			showForm = false;
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	async function remove(u) {
		error = '';
		try {
			await api(`/api/units/${u.id}`, { method: 'DELETE' });
			await load();
		} catch (e) {
			error = e.message;
		}
	}

	async function handleImportFile(file) {
		if (!file) return;
		const ok = /\.(xlsx|xls|csv)$/i.test(file.name);
		if (!ok) {
			showToast('仅支持 .xlsx / .xls / .csv 文件');
			return;
		}
		importFileName = file.name;
		try {
			const existing = new Set(list.map((u) => u.name));
			const { items, errors, warnings, problems } = await parseUnitFile(file, existing);
			importItems = items;
			importErrors = errors;
			importWarnings = warnings;
			importProblems = problems;
		} catch (e) {
			showToast('文件解析失败：' + (e.message || e));
			importItems = [];
			importErrors = [];
			importWarnings = [];
			importProblems = [];
		}
	}

	const failRows = $derived(importFailed.length ? importFailed : importProblems);

	function resetImportFile() {
		importFileName = '';
		importItems = [];
		importErrors = [];
		importWarnings = [];
		importProblems = [];
		importFailed = [];
		importResult = null;
	}

	function onDrop(e) {
		importDrag = false;
		const file = e.dataTransfer?.files?.[0];
		handleImportFile(file);
	}

	async function confirmImport() {
		if (!importItems.length) return;
		importing = true;
		try {
			const r = await api('/api/units/import', {
				method: 'POST',
				body: JSON.stringify({ items: importItems })
			});
			if (!r.failed.length) {
				showToast(`导入成功：共 ${r.created} 条`);
				showImport = false;
				resetImportFile();
			} else {
				importFailed = r.failed;
				importResult = { created: r.created };
				showToast(`导入完成：成功 ${r.created} 条，失败 ${r.failed.length} 条`);
			}
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			importing = false;
		}
	}

	load();
</script>

{#snippet cell({ row, col })}
	{#if col.key === 'name'}{row.name}
	{:else if col.key === 'unit_type'}{row.unit_type === 'weight' ? '计重' : '计数'}
	{:else if col.key === 'source'}
		{#if row.source === 'system'}<span class="tag system">系统内置</span>
		{:else}<span class="tag">手动建立</span>{/if}
	{:else if col.key === 'alias'}{row.alias || '-'}
	{:else if col.key === 'created_by'}{row.created_by || '-'}
	{:else if col.key === 'created_at'}{row.created_at || '-'}
	{:else if col.key === 'updated_by'}{row.updated_by || '-'}
	{:else if col.key === 'updated_at'}{row.updated_at || '-'}
	{:else if col.key === 'ops'}
		{#if row.source === 'system'}
			<span class="muted">不可修改</span>
		{:else}
			{#if session.can('btn:units:update')}
				<button onclick={() => startEdit(row)}>编辑</button>
			{/if}
			{#if session.can('btn:units:delete')}
				<button class="danger" onclick={() => remove(row)}>删除</button>
			{/if}
		{/if}
	{/if}
{/snippet}

<h1>单位维护</h1>

{#if error}<p class="error">{error}</p>{/if}

<div class="toolbar">
	{#if session.can('btn:units:search')}
		<div class="search">
			<input
				placeholder="搜索单位名称 / 别名"
				bind:value={query}
				onkeydown={(e) => e.key === 'Enter' && doSearch()}
			/>
			<button class="search-btn" onclick={doSearch} aria-label="搜索" title="搜索">
				<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
					<circle cx="11" cy="11" r="7" />
					<line x1="16.5" y1="16.5" x2="21" y2="21" />
				</svg>
			</button>
		</div>
	{/if}
	<div class="btn-group">
		{#if session.can('btn:units:import')}
			<button onclick={() => { resetImportFile(); showImport = true; }}>单位导入</button>
		{/if}
		{#if session.can('btn:units:create')}
			<button class="primary" onclick={startCreate}>新增单位</button>
		{/if}
	</div>
</div>

{#if toast}
	<div class="toast" role="alert">{toast}</div>
{/if}

<DataTable
	columns={COLUMNS}
	rows={paged}
	storageKey="units"
	colsPerm="btn:units:cols"
	indexOffset={(page - 1) * pageSize}
	emptyText="暂无单位"
	renderCell={cell}
/>

{#if pagerOk}
	<div class="pager">
		<label>每页显示
			<select bind:value={pageSize} onchange={() => (page = 1)}>
				{#each PAGE_SIZES as s (s)}<option value={s}>{s}</option>{/each}
			</select>
		</label>
		<span>共 {visible.length} 条</span>
		<button disabled={page <= 1} onclick={() => page--}>上一页</button>
		<span>第 {page} / {totalPages} 页</span>
		<button disabled={page >= totalPages} onclick={() => page++}>下一页</button>
	</div>
{/if}

{#if showImport}
	<div class="overlay" onclick={() => (showImport = false)}>
		<div class="modal import-modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<div class="modal-head">
				<h2>单位导入</h2>
				<button type="button" class="modal-close" onclick={() => (showImport = false)} aria-label="关闭" title="关闭">
					<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
						<line x1="6" y1="6" x2="18" y2="18" /><line x1="18" y1="6" x2="6" y2="18" />
					</svg>
				</button>
			</div>

			<div
				class="dropzone"
				class:drag={importDrag}
				onclick={() => document.querySelector('.dropzone input[type=file]')?.click()}
				ondragover={(e) => { e.preventDefault(); importDrag = true; }}
				ondragleave={() => (importDrag = false)}
				ondrop={onDrop}
			>
				{#if importFileName}
					<p class="muted">已选择：{importFileName}</p>
					<button type="button" onclick={(e) => { e.stopPropagation(); resetImportFile(); }}>重选文件</button>
				{:else}
					<p>拖拽 Excel 文件到此处</p>
					<p class="muted">支持 .xlsx / .xls / .csv，首行表头：名称、别名</p>
					<button type="button" onclick={(e) => { e.stopPropagation(); document.querySelector('.dropzone input[type=file]')?.click(); }}>选择文件</button>
				{/if}
				<input type="file" accept=".xlsx,.xls,.csv" style="display:none"
					onchange={(e) => handleImportFile(e.target.files?.[0])} />
			</div>

			<div class="tpl-row">
				<button type="button" class="tpl-btn" onclick={downloadUnitTemplate}>下载导入模板</button>
			</div>

			{#if importFileName}
				<div class="import-preview">
					<div class="preview-line">
						{#if importFailed.length}
							<span class="cb-title">导入结果：共 {importItems.length} 条，成功 {importResult?.created ?? 0} 条，失败 {importFailed.length} 条</span>
						{:else}
							<span class="cb-title">预览：共 {importItems.length + importErrors.length} 条，可成功 {Math.max(0, importItems.length - importWarnings.length)} 条，失败 {importErrors.length + importWarnings.length} 条</span>
						{/if}
						{#if failRows.length}
							<button type="button" class="tpl-btn" onclick={() => downloadProblemFile(failRows)}>下载失败数据</button>
						{/if}
					</div>
					<div class="tag-row">
						{#each importItems.slice(0, 8) as it (it.name)}
							<span class="tag">{it.name}{it.alias ? ' / ' + it.alias : ''}</span>
						{/each}
						{#if importItems.length > 8}<span class="muted">… 共 {importItems.length} 条</span>{/if}
					</div>
				</div>
			{/if}

			<div class="actions import-actions">
				<button type="button" onclick={() => (showImport = false)}>关闭</button>
				<button type="button" class="primary" disabled={importing || !importItems.length} onclick={confirmImport}>
					{importing ? '导入中…' : `提交导入（${importItems.length} 条）`}
				</button>
			</div>
		</div>
	</div>
{/if}

{#if showForm}
	<div class="overlay" onclick={() => (showForm = false)}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>{editId ? '编辑单位' : '新增单位'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); save(); }}>
				<label>名称 *<input bind:value={form.name} autocomplete="off" /></label>
				<label>别名<input bind:value={form.alias} autocomplete="off" /></label>
				<div class="actions">
					<button type="button" onclick={() => (showForm = false)}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

<style>
	h1 { font-size: 1.4rem; }
	.toolbar { display: flex; gap: 0.8rem; align-items: center; justify-content: space-between; margin-bottom: 1rem; }
	.search { position: relative; display: flex; align-items: center; }
	.search input { width: 260px; padding: 0.45rem 2.2rem 0.45rem 0.7rem; border: 1px solid #ccc; border-radius: 4px; }
	.search input:focus { outline: none; border-color: #1677ff; }
	.search-btn { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: flex; align-items: center; }
	.search-btn:hover { color: #1677ff; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	button:disabled { opacity: 0.6; cursor: default; }
	.pager { display: flex; align-items: center; gap: 0.8rem; margin-top: 0.8rem; font-size: 0.85rem; color: #666; }
	.pager select { padding: 0.3rem 0.5rem; border: 1px solid #ccc; border-radius: 4px; }
	.pager button { padding: 0.3rem 0.7rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager button:disabled { opacity: 0.5; cursor: default; }
	.tag { padding: 0.1rem 0.5rem; border-radius: 3px; background: #f0f0f0; font-size: 0.8rem; margin-right: 0.3rem; }
	.tag.system { background: #e6f4ff; color: #1677ff; }
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #c0392b; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: 360px; max-width: 92vw; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.modal input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.modal input:focus { outline: none; border-color: #1677ff; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	.btn-group { display: flex; gap: 0.5rem; }
	.modal-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.9rem; }
	.modal-head h2 { margin: 0; }
	.modal-close { background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: flex; }
	.modal-close:hover { color: #333; }
	.tpl-btn { margin-top: 0.5rem; padding: 0.3rem 0.8rem; border: 1px solid #1677ff; border-radius: 4px; background: #fff; color: #1677ff; cursor: pointer; }
	.tpl-btn:hover { background: #f0f7ff; }
	.dropzone { border: 2px dashed #d9d9d9; border-radius: 8px; padding: 1.4rem 1rem; text-align: center; cursor: pointer; }
	.dropzone.drag { border-color: #1677ff; background: #f0f7ff; }
	.dropzone p { margin: 0.2rem 0; font-size: 0.9rem; }
	.dropzone button { margin-top: 0.5rem; padding: 0.3rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #fff; cursor: pointer; }
	.import-modal { width: 640px; max-width: 94vw; max-height: 86vh; display: flex; flex-direction: column; }
	.import-preview { margin-top: 0.8rem; }
	.preview-line { display: flex; align-items: center; justify-content: space-between; gap: 0.6rem; }
	.tag-row { margin-top: 0.4rem; }
	.tpl-row { margin-top: 0.6rem; text-align: center; }
	.import-actions { margin-top: 1rem; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
</style>
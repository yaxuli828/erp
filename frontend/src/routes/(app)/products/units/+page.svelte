<script>
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
	import DataTable from '$lib/DataTable.svelte';
	import { parseUnitRows } from '$lib/unitsImport.js';
	import ImportModal from '$lib/ImportModal.svelte';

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

	// 删除/导入后列表变短时钳制页码，防止停在越界页显示空白
	$effect(() => {
		if (page > totalPages) page = totalPages;
	});

	async function load() {
		try {
			list = await api('/api/units');
			error = '';
		} catch (e) {
			// 401 由 api.js 统一跳转登录页；403 不回跳首页
			// （守卫可能把无首页权限的用户弹回本页形成死循环），改为页内提示
			error = e.status === 403 ? '没有查看单位的权限，请联系管理员开通' : e.message;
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

	function closeForm() {
		showForm = false;
		toast = '';
	}

	async function save() {
		// 按钮 disabled 不阻断回车触发的隐式提交，守卫防重复请求
		if (saving) return;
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

	let unitDeleting = false;
	async function remove(u) {
		// 在途守卫：请求期间双击会让第二个 DELETE 返回 404，假错误提示覆盖成功提示
		if (unitDeleting) return;
		unitDeleting = true;
		try {
			await api(`/api/units/${u.id}`, { method: 'DELETE' });
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			unitDeleting = false;
		}
	}

	function validateUnits(rows, existing) {
		const r = parseUnitRows(rows, existing);
		return { items: r.items, errors: r.errors, warnings: r.warnings, problems: r.problems };
	}

	async function submitUnits(items, opts = {}) {
		const r = await api('/api/units/import', {
			method: 'POST',
			body: JSON.stringify({ items }),
			...opts
		});
		await load();
		return r;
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

<div class="page-head">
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
			<button onclick={() => (showImport = true)}>单位导入</button>
		{/if}
		{#if session.can('btn:units:create')}
			<button class="primary" onclick={startCreate}>新增单位</button>
		{/if}
	</div>
	</div>
</div>

{#if toast && !showForm}
	<div class="toast" role="alert">{toast}</div>
{/if}

<div class="list-wrap">
	<DataTable
		columns={COLUMNS}
		rows={paged}
		storageKey="units"
		colsPerm="btn:units:cols"
		indexOffset={(page - 1) * pageSize}
		emptyText="暂无单位"
		renderCell={cell}
	/>
</div>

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
	<ImportModal
		title="单位导入"
		headers={['名称', '别名']}
		example={[
			['米', 'm'],
			['公斤', 'kg']
		]}
		templateName="单位导入模板.xlsx"
		problemName="问题数据-单位导入.xlsx"
		existing={new Set(list.map((u) => u.name.toLowerCase()))}
		validate={validateUnits}
		submit={submitUnits}
		onclose={() => (showImport = false)}
	/>
{/if}

{#if showForm}
	<div class="overlay" onclick={closeForm} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>{editId ? '编辑单位' : '新增单位'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); save(); }}>
				<label>名称 *<input bind:value={form.name} autocomplete="off" /></label>
				<label>别名<input bind:value={form.alias} autocomplete="off" /></label>
				<div class="actions">
					<button type="button" onclick={closeForm}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

<style>
	h1 { font-size: 1.4rem; margin: 0 0 0.4rem; }
	.page-head { padding-top: 0.2rem; }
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
	/* 列表区域按视口高度动态固定，表格内部滚动（表头吸顶），分页条固定在列表下方 */
	.list-wrap { height: calc(100vh - 260px); min-height: 300px; display: flex; flex-direction: column; }
	.list-wrap :global(.table-card) { flex: 1; min-height: 0; display: flex; flex-direction: column; }
	.list-wrap :global(.table-scroll) { flex: 1; min-height: 0; overflow-y: auto; }
	.list-wrap :global(thead th) { position: sticky; top: 0; z-index: 2; background: #fff; }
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
	.import-actions { margin-top: 1rem; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
	.modal { position: relative; }
	.modal .toast { position: absolute; top: 10px; }
</style>
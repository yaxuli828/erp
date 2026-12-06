<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';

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
	let showCols = $state(false);

	// ---- 列配置（显示/排序，操作列固定）----
	const COL_LABELS = {
		name: '名称',
		unit_type: '类型',
		source: '来源',
		alias: '别名',
		created_by: '建立人',
		created_at: '建立时间',
		updated_by: '修改人',
		updated_at: '最后修改时间'
	};

	// 列配置按登录账号隔离：每个操作员自己的调整只对自己生效
	function currentUsername() {
		try {
			const token = localStorage.getItem('erp_token');
			if (!token) return 'anon';
			let b64 = token.split('.')[1].replace(/-/g, '+').replace(/_/g, '/');
			b64 += '='.repeat((4 - (b64.length % 4)) % 4);
			const payload = JSON.parse(atob(b64));
			return payload.username || 'anon';
		} catch {
			return 'anon';
		}
	}
	const COL_KEY = `erp_units_columns_${currentUsername()}`;
	const DEFAULT_COLS = Object.keys(COL_LABELS).map((key) => ({ key, visible: true }));

	function loadCols() {
		try {
			const raw = localStorage.getItem(COL_KEY);
			if (raw) {
				const parsed = JSON.parse(raw);
				if (Array.isArray(parsed) && parsed.length) return parsed;
			}
		} catch {}
		return DEFAULT_COLS.map((c) => ({ ...c }));
	}
	let colConfig = $state(loadCols());

	function saveCols() {
		localStorage.setItem(COL_KEY, JSON.stringify(colConfig));
	}
	function toggleCol(col) {
		col.visible = !col.visible;
		saveCols();
	}
	function reorder(from, to) {
		if (from === to || from < 0 || to < 0 || from >= colConfig.length || to >= colConfig.length) return;
		const arr = colConfig;
		const [item] = arr.splice(from, 1);
		arr.splice(to, 0, item);
		colConfig = [...arr];
		saveCols();
	}

	let dragIndex = $state(-1);
	let dragOver = $state(-1);
	const visibleCols = $derived(colConfig.filter((c) => c.visible));
	// 数据权限：列级可见性
	const COL_KEYS = ['name', 'unit_type', 'source', 'alias', 'created_by', 'created_at', 'updated_by', 'updated_at'];
	const colAllowed = $derived(
		Object.fromEntries(COL_KEYS.map((k) => [k, session.can(`data:units:col:${k}`)]))
	);
	const shownCols = $derived(visibleCols.filter((c) => colAllowed[c.key] !== false));

	// ---- 数据 ----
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

	load();
</script>

{#snippet cell(u, key)}
	{#if key === 'name'}{u.name}
	{:else if key === 'unit_type'}{u.unit_type === 'weight' ? '计重' : '计数'}
	{:else if key === 'source'}
		{#if u.source === 'system'}<span class="tag system">系统内置</span>
		{:else}<span class="tag">手动建立</span>{/if}
	{:else if key === 'alias'}{u.alias || '-'}
	{:else if key === 'created_by'}{u.created_by || '-'}
	{:else if key === 'created_at'}{u.created_at || '-'}
	{:else if key === 'updated_by'}{u.updated_by || '-'}
	{:else if key === 'updated_at'}{u.updated_at || '-'}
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
	{#if session.can('btn:units:create')}
		<button class="primary" onclick={startCreate}>新增单位</button>
	{/if}
</div>

{#if toast}
	<div class="toast" role="alert">{toast}</div>
{/if}

{#if showForm}
	<div class="overlay" onclick={() => (showForm = false)}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>{editId ? '编辑单位' : '新增单位'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); save(); }}>
				<label>名称 *<input bind:value={form.name} /></label>
				<label>别名<input bind:value={form.alias} /></label>
				<div class="actions">
					<button type="button" onclick={() => (showForm = false)}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showCols}
	<div class="overlay" onclick={() => (showCols = false)}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>列设置</h2>
			<p class="hint">勾选要显示的列；<b>按住行拖动</b>可调整顺序；操作列固定显示、不受影响</p>
			{#each colConfig as col, i (col.key)}
				<div
					class="col-row"
					class:dragging={dragIndex === i}
					class:dragover={dragOver === i && dragIndex !== i}
					draggable={colAllowed[col.key] !== false}
					ondragstart={() => (dragIndex = i)}
					ondragover={(e) => {
						e.preventDefault();
						dragOver = i;
					}}
					ondragenter={(e) => e.preventDefault()}
					ondrop={(e) => {
						e.preventDefault();
						reorder(dragIndex, i);
						dragIndex = -1;
						dragOver = -1;
					}}
					ondragend={() => {
						dragIndex = -1;
						dragOver = -1;
					}}
				>
					<span class="grip" title="拖动排序">
						<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor">
							<circle cx="9" cy="6" r="1.6" /><circle cx="15" cy="6" r="1.6" />
							<circle cx="9" cy="12" r="1.6" /><circle cx="15" cy="12" r="1.6" />
							<circle cx="9" cy="18" r="1.6" /><circle cx="15" cy="18" r="1.6" />
						</svg>
					</span>
					<label class="cb">
						<input type="checkbox" checked={col.visible && colAllowed[col.key] !== false} disabled={colAllowed[col.key] === false} onchange={() => toggleCol(col)} />
						{COL_LABELS[col.key]}
						{#if colAllowed[col.key] === false}<span class="muted">（无列权限）</span>{/if}
					</label>
				</div>
			{/each}
			<div class="actions">
				<button class="primary" onclick={() => (showCols = false)}>完成</button>
			</div>
		</div>
	</div>
{/if}

<div class="table-card">
	<table>
		<thead>
			<tr>
				<th>序号</th>
				{#each shownCols as col (col.key)}
					<th>{COL_LABELS[col.key]}</th>
				{/each}
				<th>操作</th>
				<th class="gear-th">
					{#if session.can('btn:units:cols')}
					<button class="gear-btn" title="列设置" onclick={() => (showCols = true)} aria-label="列设置">
						<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
							<circle cx="12" cy="12" r="3" />
							<path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
						</svg>
					</button>
					{/if}
				</th>
			</tr>
		</thead>
		<tbody>
			{#each paged as u, idx (u.id)}
				<tr>
					<td>{(page - 1) * pageSize + idx + 1}</td>
					{#each shownCols as col (col.key)}
						<td>{@render cell(u, col.key)}</td>
					{/each}
					<td class="ops">
						{#if u.source === 'system'}
							<span class="muted">不可修改</span>
						{:else}
							<button onclick={() => startEdit(u)}>编辑</button>
							<button class="danger" onclick={() => remove(u)}>删除</button>
						{/if}
					</td>
					<td class="gear-td"></td>
				</tr>
			{/each}
		</tbody>
	</table>
</div>

{#if pagerOk}
<div class="pager">
	<label class="ps">
		每页显示
		<select bind:value={pageSize} onchange={() => (page = 1)}>
			{#each PAGE_SIZES as n (n)}
				<option value={n}>{n}</option>
			{/each}
		</select>
		条
	</label>
	<span class="total">共 {visible.length} 条</span>
	<button disabled={page <= 1} onclick={() => page--}>上一页</button>
	<span class="info">第 {page} / {totalPages} 页</span>
	<button disabled={page >= totalPages} onclick={() => page++}>下一页</button>
</div>
{/if}

<style>
	h1 { font-size: 1.4rem; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	button:disabled { opacity: 0.6; cursor: default; }
	.toolbar { display: flex; gap: 0.8rem; align-items: center; justify-content: space-between; margin-bottom: 1rem; }
	.search { position: relative; display: flex; align-items: center; }
	.search input { width: 260px; padding: 0.45rem 2.2rem 0.45rem 0.7rem; border: 1px solid #ccc; border-radius: 4px; }
	.search input:focus { outline: none; border-color: #1677ff; }
	.search-btn {
		position: absolute;
		right: 4px;
		top: 50%;
		transform: translateY(-50%);
		background: none;
		border: none;
		padding: 2px;
		cursor: pointer;
		color: #999;
		display: flex;
		align-items: center;
	}
	.search-btn:hover { color: #1677ff; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: 360px; max-width: 92vw; max-height: 80vh; overflow-y: auto; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.modal input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.modal input:focus { outline: none; border-color: #1677ff; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	.hint { font-size: 0.8rem; color: #999; margin: 0 0 0.8rem; }
	.col-row { display: flex; align-items: center; gap: 0.5rem; padding: 0.4rem 0.2rem; border-bottom: 1px solid #f0f0f0; cursor: grab; }
	.col-row:active { cursor: grabbing; }
	.col-row.dragging { opacity: 0.45; }
	.col-row.dragover { border-top: 2px solid #1677ff; }
	.col-row .grip { color: #bbb; display: flex; align-items: center; }
	.col-row .cb { display: flex; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #333; margin: 0; flex-direction: row; cursor: pointer; }
	.col-row .cb input { padding: 0; }
	.table-card { background: #fff; border-radius: 8px; box-shadow: 0 1px 4px rgb(0 0 0 / 0.06); overflow-x: auto; }
	table { border-collapse: separate; border-spacing: 0; width: 100%; }
	th { background: #f5f7fa; color: #666; font-size: 0.85rem; font-weight: 600; text-align: left; padding: 0.65rem 0.9rem; white-space: nowrap; }
	.gear-th { width: 44px; }
	.gear-btn { background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: flex; margin-left: auto; }
	.gear-btn:hover { color: #1677ff; }
	td { padding: 0.65rem 0.9rem; border-bottom: 1px solid #f0f0f0; font-size: 0.9rem; white-space: nowrap; }
	tbody tr:last-child td { border-bottom: none; }
	tbody tr:nth-child(even) td { background: #fafafa; }
	tbody tr:hover td { background: #f0f7ff; }
	.gear-td { border-bottom: 1px solid #f0f0f0; }
	.ops { white-space: nowrap; }
	.ops button { padding: 0.25rem 0.7rem; font-size: 0.85rem; background: #fff; border: 1px solid #d9d9d9; border-radius: 4px; color: #1677ff; cursor: pointer; }
	.ops button.danger { color: #c0392b; }
	.ops button:hover { border-color: currentColor; }
	.tag { padding: 0.1rem 0.5rem; border-radius: 3px; background: #f0f0f0; font-size: 0.8rem; }
	.tag.system { background: #e6f4ff; color: #1677ff; }
	.muted { color: #999; font-size: 0.85rem; }
	.pager { display: flex; gap: 0.6rem; align-items: center; justify-content: flex-end; margin-top: 0.8rem; }
	.pager .ps { display: flex; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #666; margin-right: auto; }
	.pager .ps select { padding: 0.25rem 0.4rem; border: 1px solid #d9d9d9; border-radius: 4px; }
	.pager button { padding: 0.3rem 0.8rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager button:disabled { color: #bbb; cursor: default; }
	.pager .total, .pager .info { font-size: 0.85rem; color: #666; }
	.error { color: #c0392b; }
	.toast {
		position: fixed;
		top: 24px;
		left: 50%;
		transform: translateX(-50%);
		background: rgb(0 0 0 / 0.75);
		color: #fff;
		padding: 0.5rem 1.2rem;
		border-radius: 4px;
		font-size: 0.9rem;
		z-index: 100;
	}
</style>
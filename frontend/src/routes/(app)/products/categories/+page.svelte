<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';

	let cats = $state([]);
	let error = $state('');
	let toast = $state('');
	let toastTimer = null;
	let saving = $state(false);
	let expanded = $state({});
	let query = $state('');
	let applied = $state('');

	const hasKids = (c) => byParent(c.id).length > 0;

	let showCat = $state(false);
	let catEditId = $state(0);
	let catForm = $state({ name: '', parent_id: null, parent_name: '' });
	let showDel = $state(false);
	let delTarget = $state(null);

	const filteredCats = $derived(
		cats.filter((c) => {
			const q = applied.trim();
			return !q || c.name.includes(q);
		})
	);

	const tree = $derived([...cats].sort((a, b) => a.level - b.level || a.id - b.id));
	const roots = $derived(tree.filter((c) => !c.parent_id));
	const byParent = (pid) => tree.filter((c) => c.parent_id === pid);

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	async function load() {
		try {
			cats = await api('/api/categories');
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else if (e.status === 403) await goto('/');
			else error = e.message;
		}
	}

	function startCreateRoot() {
		catEditId = 0;
		catForm = { name: '', parent_id: null, parent_name: '' };
		showCat = true;
	}

	function startCreateChild(c) {
		catEditId = 0;
		catForm = { name: '', parent_id: c.id, parent_name: c.name };
		showCat = true;
	}

	function startRename(c) {
		catEditId = c.id;
		catForm = { name: c.name, parent_id: c.parent_id, parent_name: c.parent_name || '' };
		showCat = true;
	}

	function askDelete(c) {
		delTarget = c;
		showDel = true;
	}

	async function saveCat() {
		saving = true;
		try {
			if (catEditId) {
				await api(`/api/categories/${catEditId}`, {
					method: 'PUT',
					body: JSON.stringify({ name: catForm.name, parent_id: catForm.parent_id })
				});
				showToast('分类已改名');
			} else {
				await api('/api/categories', {
					method: 'POST',
					body: JSON.stringify({ name: catForm.name, parent_id: catForm.parent_id })
				});
				showToast('分类已创建');
			}
			showCat = false;
			if (!catEditId && catForm.parent_id) {
				expanded = { ...expanded, [catForm.parent_id]: true };
			}
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	async function confirmDelete() {
		try {
			await api(`/api/categories/${delTarget.id}`, { method: 'DELETE' });
			showToast('分类已删除');
			showDel = false;
			await load();
		} catch (e) {
			showToast(e.message);
		}
	}

	const levelName = (n) => ['', '一级', '二级', '三级'][n] || n;

	

	load();
</script>

{#snippet node(c)}
		<div class="tnode lv{c.level}">
			{#if hasKids(c)}
				<button
					type="button"
					class="ttoggle"
					title={expanded[c.id] ? '收起' : '展开'}
					onclick={(e) => {
						e.stopPropagation();
						expanded = { ...expanded, [c.id]: !expanded[c.id] };
					}}
				>
					<svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true">
						<rect x="1" y="1" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.2" />
						<line x1="4" y1="7" x2="10" y2="7" stroke="currentColor" stroke-width="1.2" />
						{#if !expanded[c.id]}
							<line x1="7" y1="4" x2="7" y2="10" stroke="currentColor" stroke-width="1.2" />
						{/if}
					</svg>
				</button>
			{:else}
				<span class="tspacer"></span>
			{/if}
			<span class="tname">{c.name}</span>
			<span class="tacts">
				{#if c.level < 3 && session.can('btn:categories:create')}
					<button title="增加子分类" onclick={(e) => { e.stopPropagation(); startCreateChild(c); }}>增</button>
				{/if}
				{#if session.can('btn:categories:update')}
					<button title="改名" onclick={(e) => { e.stopPropagation(); startRename(c); }}>改</button>
				{/if}
				{#if session.can('btn:categories:delete')}
					<button class="danger" title="删除" onclick={(e) => { e.stopPropagation(); askDelete(c); }}>删</button>
				{/if}
			</span>
		</div>
		{#if expanded[c.id]}
			{#each byParent(c.id) as ch (ch.id)}
				{@render node(ch)}
			{/each}
		{/if}
	{/snippet}

<h1>分类维护</h1>

{#if error}<p class="error">{error}</p>{/if}
{#if toast}<div class="toast" role="alert">{toast}</div>{/if}

<div class="toolbar">
	{#if session.can('btn:categories:search')}
		<div class="search">
			<input
				placeholder="搜索分类名称"
				bind:value={query}
				onkeydown={(e) => e.key === 'Enter' && (applied = query)}
			/>
			<button class="search-btn" onclick={() => (applied = query)} aria-label="搜索" title="搜索">
				<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
					<circle cx="11" cy="11" r="7" /><line x1="16.5" y1="16.5" x2="21" y2="21" />
				</svg>
			</button>
		</div>
	{:else}
		<span></span>
	{/if}
	{#if session.can('btn:categories:create')}
		<button class="primary" onclick={startCreateRoot}>新增一级分类</button>
	{/if}
</div>

<div class="split">
	<div class="left-card table-card">
		<div class="left-head">
			<span class="cb-title">分类树</span>
		</div>
		<div class="tree">
			{#each roots as r (r.id)}
				{@render node(r)}
			{:else}
				<span class="muted" style="padding: 0.5rem;">暂无分类</span>
			{/each}
		</div>
	</div>

	<div class="right-card">
		<div class="table-card">
			<table>
				<thead>
					<tr>
						<th>序号</th><th>分类名称</th><th>分列级别</th><th>上级分类名称</th>
						<th>建立人</th><th>建立时间</th><th>修改人</th><th>最后修改时间</th>
					</tr>
				</thead>
				<tbody>
					{#each filteredCats as c, i (c.id)}
						<tr>
							<td>{i + 1}</td>
							<td>{c.name}</td>
							<td>{levelName(c.level)}</td>
							<td>{c.parent_name || '-'}</td>
							<td>{c.created_by || '-'}</td>
							<td>{c.created_at || '-'}</td>
							<td>{c.updated_by || '-'}</td>
							<td>{c.updated_at || '-'}</td>
						</tr>
					{:else}
						<tr><td colspan="8" class="muted">{applied ? '未找到匹配的分类' : '暂无分类，请先在左侧新增'}</td></tr>
					{/each}
				</tbody>
			</table>
		</div>
	</div>
</div>

{#if showCat}
	<div class="overlay" onclick={() => (showCat = false)}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>{catEditId ? '分类改名' : catForm.parent_id ? '新增子分类' : '新增一级分类'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveCat(); }}>
				{#if catForm.parent_id}
					<p class="muted parent-line">上级分类：{catForm.parent_name}</p>
				{/if}
				<label>分类名称 *<input bind:value={catForm.name} autocomplete="off" required /></label>
				<div class="actions">
					<button type="button" onclick={() => (showCat = false)}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showDel}
	<div class="overlay" onclick={() => (showDel = false)}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>删除分类</h2>
			<p>确定删除分类「{delTarget?.name}」吗？</p>
			<div class="actions">
				<button type="button" onclick={() => (showDel = false)}>取消</button>
				<button type="button" class="danger" onclick={confirmDelete}>删除</button>
			</div>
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
	.split { display: flex; gap: 1rem; align-items: flex-start; }
	.left-card { width: 320px; flex-shrink: 0; padding: 0.8rem; height: 480px; display: flex; flex-direction: column; }
	.left-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.5rem; }
	.cb-title { font-size: 0.85rem; color: #333; font-weight: 600; }
	.tree { flex: 1; overflow-y: auto; }
	.tnode.lv1 { margin-left: 0; }
	.tnode.lv2 { margin-left: 12px; }
	.tnode.lv3 { margin-left: 24px; }
	.tnode { display: flex; align-items: center; gap: 0.4rem; padding-top: 0.35rem; padding-bottom: 0.35rem; padding-right: 0.4rem; font-size: 0.88rem; color: #333; cursor: pointer; border-radius: 0; }
	.ttoggle { background: none; border: none; padding: 0; margin-right: 0.35rem; cursor: pointer; color: #666; display: flex; align-items: center; flex-shrink: 0; }
	.ttoggle:hover { color: #1677ff; }
	.tspacer { width: 14px; margin-right: 0.35rem; flex-shrink: 0; }
	.tname { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: left; }
	.tacts { display: flex; gap: 0.25rem; flex-shrink: 0; }
	.tacts button { padding: 0.05rem 0.35rem; font-size: 0.75rem; border: 1px solid #d9d9d9; border-radius: 3px; background: #fff; color: #1677ff; cursor: pointer; }
	.tacts button.danger { color: #c0392b; }
	.tacts button:hover { border-color: currentColor; }
	.right-card { flex: 1; min-width: 0; }
	.table-card { background: #fff; border-radius: 8px; box-shadow: 0 1px 4px rgb(0 0 0 / 0.06); overflow-x: auto; }
	table { border-collapse: separate; border-spacing: 0; width: 100%; }
	th { background: #f5f7fa; color: #666; font-size: 0.85rem; font-weight: 600; text-align: left; padding: 0.65rem 0.9rem; white-space: nowrap; }
	td { padding: 0.65rem 0.9rem; border-bottom: 1px solid #f0f0f0; font-size: 0.9rem; white-space: nowrap; }
	tbody tr:last-child td { border-bottom: none; }
	tbody tr:nth-child(even) td { background: #fafafa; }
	tbody tr:hover td { background: #f0f7ff; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	button.primary.small { padding: 0.25rem 0.6rem; font-size: 0.8rem; }
	button.danger { background: #fff; border-color: #d9d9d9; color: #c0392b; }
	button:disabled { opacity: 0.6; cursor: default; }
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #c0392b; }
	.parent-line { font-size: 0.85rem; margin: -0.3rem 0 0.6rem; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: 360px; max-width: 92vw; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.modal input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.modal input:focus { outline: none; border-color: #1677ff; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
</style>
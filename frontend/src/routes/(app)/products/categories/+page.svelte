<script>
	import { api, fmtDT } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
	import DataTable from '$lib/DataTable.svelte';
	import ImportModal from '$lib/ImportModal.svelte';
	import Pager from '$lib/Pager.svelte';

	let cats = $state([]);
	let error = $state('');
	let toast = $state('');
	let toastTimer = null;
	let saving = $state(false);
	let expanded = $state({});
	let query = $state('');
	let applied = $state('');
	let showImport = $state(false);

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

	// ---- 分页 ----
	let page = $state(1);
	let pageSize = $state(200);
	const totalPages = $derived(Math.max(1, Math.ceil(filteredCats.length / pageSize)));
	const pagedCats = $derived(filteredCats.slice((page - 1) * pageSize, page * pageSize));
	// 数据变短（删除/搜索）时钳制页码，防止停在越界页显示空白
	$effect(() => {
		void filteredCats.length;
		if (page > totalPages) page = totalPages;
	});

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
			error = '';
		} catch (e) {
			// 401 由 api.js 统一跳转登录页；403 不回跳首页
			// （守卫可能把无首页权限的用户弹回本页形成死循环），改为页内提示
			error = e.status === 403 ? '没有查看分类的权限，请联系管理员开通' : e.message;
		}
	}

	function validateCategories(rows, existing) {
		const out = { items: [], errors: [], warnings: [], problems: [] };
		if (!rows || !rows.length) return out;
		// 表头识别须与 ImportModal 的表头校验别名一致（名称↔name、上级分类↔parent），
		// 否则用户把表头改成英文别名时弹窗校验通过、这里却找不到列——
		// nameIdx 兜底为 0 且 start=0 会把表头行当数据行提交
		const head = (rows[0] || []).map((c) => String(c).trim());
		let nameIdx = head.findIndex((h) => h === '名称' || h.toLowerCase() === 'name');
		let parentIdx = head.findIndex((h) => h === '上级分类' || h.toLowerCase() === 'parent');
		let start = 0;
		if (nameIdx < 0) nameIdx = 0;
		else start = 1;
		if (parentIdx < 0) parentIdx = 1;

		const seen = new Set();
		for (let i = start; i < rows.length; i++) {
			const r = rows[i] || [];
			const name = String(r[nameIdx] ?? '').trim();
			const parent = String(r[parentIdx] ?? '').trim();
			const cols = [name, parent];
			const hasAny = r.some((c) => String(c ?? '').trim() !== '');
			if (!name) {
				if (hasAny) {
					const msg = `第 ${i + 1} 行：名称（必填）未填写`;
					out.errors.push(msg);
					out.problems.push({ rowNo: i + 1, cols, reason: msg });
				}
				continue;
			}
			// 文件内/库内重复按大小写不敏感判定（对齐后端 to_lowercase 去重与 ci 唯一键）；
			// key 为 name|parent 小写，existing 由调用方以同口径小写构建
			const key = (name + '|' + parent).toLowerCase();
			if (seen.has(key)) {
				const msg = `第 ${i + 1} 行：「${name}」在文件内重复`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			seen.add(key);
			// 名称 ≤64（Unicode 码点计数，与后端一致）
			if ([...name].length > 64) {
				const msg = `第 ${i + 1} 行：名称最长 64 位`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			// 库内已存在 = 阻断（后端导入对已存在行判失败，预览口径必须一致）
			if (existing.has(key)) {
				const msg = `第 ${i + 1} 行：分类「${name}」已存在，请从文件删除后重新导入`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			out.items.push({ name, parent });
		}
		return out;
	}

	async function submitCategories(items, opts = {}) {
		const r = await api('/api/categories/import', {
			method: 'POST',
			body: JSON.stringify({ items }),
			...opts
		});
		await load();
		return r;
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

	function closeCat() {
		showCat = false;
		toast = '';
	}

	function closeDel() {
		showDel = false;
		toast = '';
	}

	async function saveCat() {
		// 按钮 disabled 不阻断回车触发的隐式提交，守卫防重复请求
		if (saving) return;
		if (!catForm.name.trim()) {
			showToast('分类名称不能为空');
			return;
		}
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

	let catDeleting = false;
	async function confirmDelete() {
		// 在途守卫：请求期间双击会让第二个 DELETE 返回 404，假错误提示覆盖成功提示
		if (catDeleting) return;
		catDeleting = true;
		try {
			await api(`/api/categories/${delTarget.id}`, { method: 'DELETE' });
			showToast('分类已删除');
			showDel = false;
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			catDeleting = false;
		}
	}

	const levelName = (n) => ['', '一级', '二级', '三级'][n] || n;

	const CAT_COLUMNS = [
		{ key: 'name', label: '分类名称' },
		{ key: 'level', label: '分列级别' },
		{ key: 'parent_name', label: '上级分类名称' },
		{ key: 'created_by', label: '建立人' },
		{ key: 'created_at', label: '建立时间' },
		{ key: 'updated_by', label: '修改人' },
		{ key: 'updated_at', label: '最后修改时间' }
	];

	

	load();
</script>

{#snippet catCell({ row, col })}
	{#if col.key === 'name'}{row.name}
	{:else if col.key === 'level'}{levelName(row.level)}
	{:else if col.key === 'parent_name'}{row.parent_name || '-'}
	{:else if col.key === 'created_by'}{row.created_by || '-'}
	{:else if col.key === 'created_at'}{fmtDT(row.created_at)}
	{:else if col.key === 'updated_by'}{row.updated_by || '-'}
	{:else if col.key === 'updated_at'}{fmtDT(row.updated_at)}
	{/if}
{/snippet}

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

<div class="page-head">
	<h1>分类维护</h1>

	{#if error}<p class="error">{error}</p>{/if}
	{#if toast && !showCat && !showDel}<div class="toast" role="alert">{toast}</div>{/if}

	<div class="toolbar">
		{#if session.can('btn:categories:search')}
			<div class="search">
				<input
					placeholder="搜索分类名称"
					bind:value={query}
					onkeydown={(e) => e.key === 'Enter' && (applied = query, (page = 1))}
				/>
				<button class="search-btn" onclick={() => (applied = query, (page = 1))} aria-label="搜索" title="搜索">
					<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
						<circle cx="11" cy="11" r="7" /><line x1="16.5" y1="16.5" x2="21" y2="21" />
					</svg>
				</button>
			</div>
		{:else}
			<span></span>
		{/if}
		<div class="btn-group">
			{#if session.can('btn:categories:import')}
				<button onclick={() => (showImport = true)}>分类导入</button>
			{/if}
			{#if session.can('btn:categories:create')}
				<button class="primary" onclick={startCreateRoot}>新增一级分类</button>
			{/if}
		</div>
	</div>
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
		<DataTable
			columns={CAT_COLUMNS}
			rows={pagedCats}
			storageKey="categories"
			colsPerm="btn:categories:cols"
			indexOffset={(page - 1) * pageSize}
			emptyText={applied ? '未找到匹配的分类' : '暂无分类，请先在左侧新增'}
			renderCell={catCell}
		/>
	</div>
</div>

<Pager bind:page bind:pageSize total={filteredCats.length} />

{#if showImport}
	<ImportModal
		title="分类导入"
		headers={['名称', '上级分类']}
		example={[
			['休闲食品', ''],
			['饮料', '休闲食品']
		]}
		templateName="分类导入模板.xlsx"
		problemName="问题数据-分类导入.xlsx"
		existing={new Set(cats.map((c) => (c.name + '|' + (c.parent_name || '')).toLowerCase()))}
		validate={validateCategories}
		submit={submitCategories}
		onclose={() => (showImport = false)}
	/>
{/if}

{#if showCat}
	<div class="overlay" onclick={closeCat} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>{catEditId ? '分类改名' : catForm.parent_id ? '新增子分类' : '新增一级分类'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveCat(); }}>
				{#if catForm.parent_id}
					<p class="muted parent-line">上级分类：{catForm.parent_name}</p>
				{/if}
				<label>分类名称 *<input bind:value={catForm.name} autocomplete="off" /></label>
				<div class="actions">
					<button type="button" onclick={closeCat}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showDel}
	<div class="overlay" onclick={closeDel} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>删除分类</h2>
			<p>确定删除分类「{delTarget?.name}」吗？</p>
			<div class="actions">
				<button type="button" onclick={closeDel}>取消</button>
				<button type="button" class="danger" onclick={confirmDelete}>删除</button>
			</div>
		</div>
	</div>
{/if}

<style>
	h1 { font-size: 1.4rem; margin: 0 0 0.4rem; }
	.page-head { padding-top: 0.2rem; }
	.toolbar { display: flex; gap: 0.8rem; align-items: center; justify-content: space-between; margin-bottom: 1rem; }
	.btn-group { display: flex; gap: 0.5rem; }
	.search { position: relative; display: flex; align-items: center; }
	.search input { width: 260px; padding: 0.45rem 2.2rem 0.45rem 0.7rem; border: 1px solid #ccc; border-radius: 4px; }
	.search input:focus { outline: none; border-color: #1677ff; }
	.search-btn { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: flex; align-items: center; }
	.search-btn:hover { color: #1677ff; }
	/* 260px 预留与其余列表页一致：页头 + 分页条 + 主内容内边距，保证整页不出现垂直滚动条 */
	.split { display: flex; gap: 1rem; align-items: stretch; height: calc(100vh - 260px); min-height: 360px; }
	/* 宽度按展开后的树内容自适应（含行尾操作按钮），多余空间留给右侧列表 */
	.left-card { width: max-content; min-width: 210px; max-width: 45%; flex-shrink: 0; padding: 0.8rem; display: flex; flex-direction: column; min-height: 0; }
	.left-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.5rem; }
	.cb-title { font-size: 0.85rem; color: #333; font-weight: 600; }
	.tree { flex: 1; overflow-y: auto; min-height: 0; }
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
	.tacts button.danger { color: #ff4d4f; }
	.tacts button:hover { border-color: currentColor; }
	.right-card { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; overflow: hidden; }
	/* 列表内部滚动：表头吸在卡片顶部，滚动条只在右侧列表内 */
	.right-card :global(.table-card) { flex: 1; min-height: 0; display: flex; flex-direction: column; }
	.right-card :global(.table-scroll) { flex: 1; min-height: 0; overflow-y: auto; }
	.right-card :global(thead th) { position: sticky; top: 0; z-index: 2; background: #fff; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	button.primary.small { padding: 0.25rem 0.6rem; font-size: 0.8rem; }
	button.danger { background: #fff; border-color: #d9d9d9; color: #ff4d4f; }
	button:disabled { opacity: 0.6; cursor: default; }
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #ff4d4f; }
	.parent-line { font-size: 0.85rem; margin: -0.3rem 0 0.6rem; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: 360px; max-width: 92vw; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.modal input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.modal input:focus { outline: none; border-color: #1677ff; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
	.modal { position: relative; }
	.modal .toast { position: absolute; top: 10px; }
</style>
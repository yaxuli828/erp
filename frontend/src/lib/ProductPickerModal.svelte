<script>
	import { onMount } from 'svelte';
	import { api } from '$lib/api';

	// 商品复选选择器（公共组件，可被任意页面复用）：
	// 上方 = 搜索框 + 查看已选（小面板可单个删除）；中部 = 左树型分类 / 右带表头商品列表（复选框，服务端分页）；
	// 底部 = 取消 / 确定。组件内部自治：自取分类树与商品列表；selected/disabledIds 仅用于初始化勾选与禁用态。
	// props：
	//   open          $bindable 显隐
	//   title         弹窗标题
	//   selected      初始已选商品 id 数组（调用方在打开前构造好）
	//   disabledIds   禁用勾选的商品 id 集合（如已绑定其他模版的商品）
	//   disabledText  禁用行尾提示文案（缺省「已绑定其他模版」）
	//   confirmText   确定按钮文案（缺省「确定」）
	//   onconfirm     (ids: number[]) => Promise：确定回调；调用方负责保存，成功时自行关闭 open；抛错则保持打开
	//   onclose       关闭回调（取消 / 遮罩点击）

	let {
		open = $bindable(false),
		title = '选择商品',
		selected = $bindable([]),
		selectedInfo = {},
		disabledIds = new Set(),
		disabledText = '已绑定其他模版',
		confirmText = '确定',
		onconfirm,
		onclose
	} = $props();

	const PAGE_SIZES = [200, 400, 800, 1000];

	// ---- 分类树 ----
	let cats = $state([]);
	let expanded = $state({});
	let selectedId = $state(0);

	const byParent = (pid) => cats.filter((c) => c.parent_id === pid);
	const roots = $derived(byParent(null));

	function hasKids(c) {
		return cats.some((x) => x.parent_id === c.id);
	}

	// ---- 商品列表（服务端分页 + 搜索 + 分类过滤）----
	let query = $state('');
	let applied = $state('');
	let products = $state([]);
	let total = $state(0);
	let page = $state(1);
	let pageSize = $state(200);
	let pages = $derived(Math.max(1, Math.ceil(total / pageSize)));
	let listError = $state('');
	let listLoading = $state(false);
	let reqSeq = 0;

	const totalPages = (n) => Math.max(1, Math.ceil(n / pageSize));

	async function loadProducts() {
		const seq = ++reqSeq;
		listLoading = true;
		listError = '';
		try {
			const qs = new URLSearchParams({ page: String(page), page_size: String(pageSize) });
			if (selectedId) qs.set('category_id', String(selectedId));
			if (applied) qs.set('q', applied);
			const d = await api(`/api/products?${qs}`);
			if (seq !== reqSeq) return;
			products = d.items;
			total = d.total;
		} catch (e) {
			if (seq !== reqSeq) return;
			listError = e.message;
		} finally {
			if (seq === reqSeq) listLoading = false;
		}
	}

	// ---- 勾选状态（初始化自 selected；跨页/翻页保持）----
	let checked = $state(new Set());
	let checkedInfo = $state({}); // id -> {name, code, unit}，用于「查看已选」面板展示

	// selected/selectedInfo 变化时同步重建勾选：组件实例被复用（如绑定弹窗未关时切换模版，
	// key 未触发重建）时，仅靠 onMount 初始化会导致勾选残留为上一个模版的状态（H3）。
	// 用 $effect 保证无论实例是否重建，勾选始终跟随调用方传入的 selected。
	$effect(() => {
		const next = new Set(selected);
		const nextInfo = {};
		for (const id of selected) {
			// 回显项的名称/编码来自调用方（已选面板展示用），避免显示"商品#id"兜底
			if (selectedInfo[id]) nextInfo[id] = selectedInfo[id];
		}
		checked = next;
		checkedInfo = nextInfo;
	});

	onMount(async () => {
		try {
			cats = await api('/api/categories');
		} catch (e) {
			// 分类加载失败不阻塞选择（仍可在"全部分类"下勾选）
		}
		await loadProducts();
	});

	function selectCat(c) {
		selectedId = c.id;
		page = 1;
		loadProducts();
	}

	function search() {
		applied = query.trim();
		page = 1;
		loadProducts();
	}

	// 每页条数用自定义下拉（非原生 select）：原生弹层跟随系统深色模式出现黑底，与浅色规范冲突
	let sizeOpen = $state(false);
	function pickSize(n) {
		pageSize = n;
		page = 1;
		sizeOpen = false;
		loadProducts();
	}

	function goPage(p) {
		if (p < 1 || p > pages) return;
		page = p;
		loadProducts();
	}

	// 行复选框：翻页/过滤后勾选集合不变（禁用项不可变）
	function toggleRow(p, ev) {
		const next = new Set(checked);
		if (ev.currentTarget.checked) {
			next.add(p.id);
			checkedInfo = { ...checkedInfo, [p.id]: { name: p.name, code: p.code, unit: p.unit } };
		} else {
			next.delete(p.id);
		}
		checked = next;
	}

	// 表头全选：仅作用于当前页可选项
	let allOnPage = $derived(
		products.length > 0 &&
			products.filter((p) => !disabledIds.has(p.id)).every((p) => checked.has(p.id))
	);
	function toggleAll(ev) {
		const next = new Set(checked);
		if (ev.currentTarget.checked) {
			for (const p of products) {
				if (!disabledIds.has(p.id)) {
					next.add(p.id);
					checkedInfo = { ...checkedInfo, [p.id]: { name: p.name, code: p.code, unit: p.unit } };
				}
			}
		} else {
			for (const p of products) next.delete(p.id);
		}
		checked = next;
	}

	// ---- 已选小面板 ----
	let showSelected = $state(false);
	let selList = $derived(
		[...checked].map((id) => ({ id, ...(checkedInfo[id] || { name: `商品#${id}`, code: '', unit: '' }) }))
	);
	function removeSelected(id) {
		const next = new Set(checked);
		next.delete(id);
		checked = next;
	}

	// ---- 确定 ----
	let saving = $state(false);
	let toast = $state('');
	let toastTimer;

	async function confirm() {
		if (saving || !onconfirm) return;
		saving = true;
		try {
			await onconfirm([...checked]);
		} catch (e) {
			clearTimeout(toastTimer);
			toast = e.message || '保存失败';
			toastTimer = setTimeout(() => (toast = ''), 4000);
		} finally {
			saving = false;
		}
	}

	function cancel() {
		open = false;
		if (onclose) onclose();
	}

	const pageBtns = $derived(() => {
		const arr = [];
		const start = Math.max(1, Math.min(page - 2, pages - 4));
		const end = Math.min(pages, start + 4);
		for (let p = start; p <= end; p++) arr.push(p);
		return arr;
	});
</script>

{#if open}
	<div
		class="overlay"
		onclick={cancel}
		ondragover={(e) => e.preventDefault()}
		ondrop={(e) => e.preventDefault()}
	>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>{title}</h2>

			<div class="topbar">
				<div class="search">
					<input
						placeholder="搜索商品名称 / 编码 / 条码 / 规格"
						bind:value={query}
						onkeydown={(e) => e.key === 'Enter' && search()}
					/>
					<button class="search-btn" onclick={search} aria-label="搜索" title="搜索">
						<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
							<circle cx="11" cy="11" r="7" /><line x1="16.5" y1="16.5" x2="21" y2="21" />
						</svg>
					</button>
				</div>
				<button type="button" class="sel-btn" onclick={() => (showSelected = !showSelected)}>
					查看已选（{checked.size}）
				</button>
			</div>

			<div class="split">
				<div class="left-card">
					<div class="tree">
						<div class="tnode lv0" class:sel={selectedId === 0}>
							<button type="button" class="tname all" onclick={() => selectCat({ id: 0 })}>全部分类</button>
						</div>
						{#each roots as r (r.id)}
							{@render node(r)}
						{:else}
							<span class="muted" style="padding: 0.5rem;">暂无分类</span>
						{/each}
					</div>
				</div>

				<div class="right-card">
					{#if listLoading}<p class="loading">商品列表加载中…</p>{/if}
					{#if listError}<p class="error">{listError}</p>{/if}
					<div class="plist-wrap">
						<table class="plist">
							<thead>
								<tr>
									<th class="col-check" style="width:5%">
										<input
											type="checkbox"
											checked={allOnPage}
											onchange={toggleAll}
											aria-label="全选本页"
										/>
									</th>
									<!-- 列宽百分比合计恰为 100%：fixed 布局下无富余空间可分配，列宽完全确定、不随内容抖动 -->
									<th style="width:17%">编码</th>
									<th style="width:29%">名称</th>
									<th style="width:6%">单位</th>
									<th style="width:13%">规格</th>
									<th style="width:14%">分类</th>
									<th style="width:16%"></th>
								</tr>
							</thead>
							<tbody>
								{#each products as p (p.id)}
									<tr class:dis={disabledIds.has(p.id)}>
										<td class="col-check">
											<input
												type="checkbox"
												checked={checked.has(p.id)}
												disabled={disabledIds.has(p.id)}
												onchange={(e) => toggleRow(p, e)}
												aria-label={`选择商品 ${p.name}`}
											/>
										</td>
										<td>{p.code}</td>
										<td>{p.name}</td>
										<td>{p.unit}</td>
										<td>{p.spec || '-'}</td>
										<td>{p.category_name || '-'}</td>
										<td>{#if disabledIds.has(p.id)}<span class="tag dis-tag">{disabledText}</span>{/if}</td>
									</tr>
								{:else}
									{#if !listLoading}
										<tr><td colspan="7" class="muted empty">暂无商品</td></tr>
									{/if}
								{/each}
							</tbody>
						</table>
					</div>

					{#if total > 0}
						<div class="pager">
							<span>共 {total} 条</span>
							<span class="pg-wrap">每页
								<button type="button" class="pg-trigger" aria-haspopup="listbox" aria-expanded={sizeOpen} onclick={() => (sizeOpen = !sizeOpen)}>
									{pageSize}
									<svg width="10" height="6" viewBox="0 0 10 6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M1 1l4 4 4-4" /></svg>
								</button>
								{#if sizeOpen}
									<span class="pg-mask" onclick={() => (sizeOpen = false)}></span>
									<span class="pg-menu" role="listbox">
										{#each PAGE_SIZES as n (n)}
											<button type="button" role="option" aria-selected={n === pageSize} class:cur={n === pageSize} onclick={() => pickSize(n)}>{n}</button>
										{/each}
									</span>
								{/if}
							</span>
							<button disabled={page <= 1} onclick={() => goPage(page - 1)}>上一页</button>
							{#each pageBtns() as p (p)}
								<button class:cur={p === page} onclick={() => goPage(p)}>{p}</button>
							{/each}
							<button disabled={page >= pages} onclick={() => goPage(page + 1)}>下一页</button>
							<span>{page} / {pages}</span>
						</div>
					{/if}
				</div>
			</div>

			{#if showSelected}
				<div class="sel-panel" role="dialog" aria-label="已选商品">
					<div class="sel-head">
						<span>已选 {selList.length} 个商品</span>
						<button type="button" class="sel-close" onclick={() => (showSelected = false)} aria-label="关闭已选面板">×</button>
					</div>
					<div class="sel-table-wrap">
						<table class="sel-table">
							<thead>
								<tr>
									<th>编码</th>
									<th>名称</th>
									<th>单位</th>
									<th>操作</th>
								</tr>
							</thead>
							<tbody>
								{#each selList as it (it.id)}
									<tr>
										<td>{it.code}</td>
										<td class="sel-name" title={it.name}>{it.name}</td>
										<td>{it.unit || '-'}</td>
										<td>
											<button type="button" class="sel-del" onclick={() => removeSelected(it.id)} aria-label={`移除 ${it.name}`}>删除</button>
										</td>
									</tr>
								{:else}
									<tr><td colspan="4" class="muted sel-empty">尚未选择商品</td></tr>
								{/each}
							</tbody>
						</table>
					</div>
				</div>
			{/if}

			<div class="actions">
				<button type="button" onclick={cancel}>取消</button>
				<button type="button" class="primary" disabled={saving} onclick={confirm}>
					{saving ? '保存中…' : confirmText}
				</button>
			</div>
		</div>
	</div>
{/if}

{#snippet node(c)}
	<div class="tnode lv{c.level}" class:sel={selectedId === c.id}>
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
		{/if}
		<button type="button" class="tname" onclick={() => selectCat(c)}>{c.name}</button>
	</div>
	{#if expanded[c.id]}
		{#each byParent(c.id) as ch (ch.id)}
			{@render node(ch)}
		{/each}
	{/if}
{/snippet}

<style>
	.overlay {
		position: fixed;
		inset: 0;
		background: rgb(0 0 0 / 0.35);
		display: flex;
		align-items: center;
		justify-content: center;
		z-index: 50;
	}
	.modal {
		background: #fff;
		border-radius: 8px;
		padding: 1rem 1.25rem;
		/* 固定宽高：不随内容忽大忽小；小屏退化为视口限制 */
		width: 1060px;
		height: 72vh;
		max-width: 96vw;
		max-height: 90vh;
		display: flex;
		flex-direction: column;
		position: relative;
		box-shadow: 0 4px 20px rgb(0 0 0 / 0.18);
	}
	.modal h2 {
		margin: 0 0 0.75rem;
		flex-shrink: 0;
	}

	/* 上方：搜索 + 查看已选；搜索样式与列表页一致（260px 输入框 + 右侧内嵌搜索按钮） */
	.topbar {
		display: flex;
		gap: 0.75rem;
		align-items: center;
		margin-bottom: 0.6rem;
		flex-shrink: 0;
	}
	.search { position: relative; display: flex; align-items: center; }
	.search input { width: 260px; padding: 0.45rem 2.2rem 0.45rem 0.7rem; border: 1px solid #ccc; border-radius: 4px; }
	.search input:focus { outline: none; border-color: #1677ff; }
	/* 全局按钮风格对齐其它页面弹窗：灰底 #f5f5f5 / 主按钮 #1677ff 白字 */
	button {
		padding: 0.4rem 0.8rem;
		border: 1px solid #ccc;
		border-radius: 4px;
		background: #f5f5f5;
		cursor: pointer;
	}
	button.primary {
		background: #1677ff;
		border-color: #1677ff;
		color: #fff;
	}
	button:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.search-btn { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: flex; align-items: center; }
	.search-btn:hover { color: #1677ff; }
	.sel-btn {
		border: 1px solid #1677ff;
		color: #1677ff;
		border-radius: 4px;
		padding: 0.35rem 0.8rem;
		background: #fff;
		flex-shrink: 0;
	}
	.sel-btn:hover {
		background: #f2f6ff;
	}

	/* 中部：左树 / 右表 */
	.split {
		display: flex;
		gap: 0.75rem;
		min-height: 0;
		flex: 1;
	}
	.left-card {
		width: 220px;
		flex-shrink: 0;
		border: 1px solid #e5e6eb;
		border-radius: 6px;
		overflow-y: auto;
		padding: 0.5rem;
	}
	/* 与商品维护页树一致：行级阶梯缩进，加减号紧贴上级分类名 */
	.tnode {
		display: flex;
		align-items: center;
		gap: 0.4rem;
		padding-top: 0.35rem;
		padding-bottom: 0.35rem;
		padding-right: 0.4rem;
		font-size: 0.88rem;
		color: #333;
	}
	.tnode.lv1 { margin-left: 0; }
	.tnode.lv2 { margin-left: 12px; }
	.tnode.lv3 { margin-left: 24px; }
	.tname {
		background: none;
		border: none;
		text-align: left;
		padding: 3px 4px;
		border-radius: 4px;
		flex: 1;
	}
	.tname:hover { background: #f2f6ff; }
	.tnode.sel .tname { color: #1677ff; font-weight: 600; }
	.ttoggle {
		width: 18px;
		height: 18px;
		display: inline-flex;
		align-items: center;
		justify-content: center;
		border: none;
		background: none;
		color: #666;
		padding: 0;
		margin-right: 0;
		cursor: pointer;
		flex-shrink: 0;
	}
	.ttoggle:hover { color: #1677ff; }
	.tname.all { font-weight: 600; }

	.right-card {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		border: 1px solid #e5e6eb;
		border-radius: 6px;
		overflow: hidden;
	}
	.plist {
		width: 100%;
		border-collapse: collapse;
		font-size: 13px;
		/* 固定列宽：切换分类/搜索/翻页时列宽不随内容抖动（与 DataTable fixed 模式同思路） */
		table-layout: fixed;
	}
	.plist th, .plist td {
		border-bottom: 1px solid #f0f0f0;
		text-align: left;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	/* 与列表页统一行高：表头 0.4rem 内边距，数据行固定 32px 垂直居中 */
	.plist th { background: #f5f7fa; color: #666; font-weight: 600; position: sticky; top: 0; z-index: 1; padding: 0.4rem 0.9rem; }
	.plist td { height: 32px; box-sizing: border-box; padding: 0 0.9rem; }
	.col-check { width: 36px; text-align: center; }
	.plist tr:hover td { background: #f7faff; }
	.plist tr.dis td { color: #bbb; }
	.plist tr.dis:hover td { background: none; }
	.dis-tag { background: #f5f5f5; color: #999; font-size: 0.75rem; padding: 1px 6px; border-radius: 4px; }
	.empty { padding: 1rem; text-align: center; }

	.plist-wrap {
		max-height: none;
		flex: 1;
		min-height: 0;
		overflow-y: auto;
	}

	.pager {
		display: flex;
		gap: 0.4rem;
		align-items: center;
		padding: 0.5rem 0.6rem;
		border-top: 1px solid #f0f0f0;
		font-size: 0.85rem;
		flex-shrink: 0;
		flex-wrap: wrap;
		color: #666;
	}
	/* 与 Pager 组件同款自定义下拉：触发器白底小边框，菜单向上弹、白底浅边框（不跟随系统深色） */
	.pg-wrap { position: relative; display: inline-flex; align-items: center; gap: 0.4rem; }
	.pg-trigger { display: inline-flex; align-items: center; gap: 0.5rem; padding: 0.3rem 0.5rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; font-size: 13px; color: #333; cursor: pointer; }
	.pg-trigger:hover { border-color: #1677ff; }
	.pg-mask { position: fixed; inset: 0; z-index: 59; }
	.pg-menu { position: absolute; bottom: calc(100% + 4px); right: 0; z-index: 60; min-width: 76px; display: flex; flex-direction: column; background: #fff; border: 1px solid #e5e6eb; border-radius: 4px; box-shadow: 0 2px 8px rgb(0 0 0 / 0.15); padding: 0.2rem 0; }
	.pg-menu button { padding: 0.3rem 0.7rem; border: none; background: none; font-size: 13px; color: #333; text-align: left; cursor: pointer; }
	.pg-menu button:hover { background: #f2f6ff; color: #1677ff; }
	.pg-menu button.cur { color: #1677ff; font-weight: 600; }
	/* 仅直接子级按钮套分页按钮样式，避免覆盖触发器与菜单项 */
	.pager > button {
		padding: 0.3rem 0.7rem;
		border: 1px solid #d9d9d9;
		border-radius: 4px;
		background: #fff;
		cursor: pointer;
	}
	.pager > button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.pager > button.cur {
		background: #1677ff;
		color: #fff;
		border-color: #1677ff;
	}

	/* 已选小面板：覆盖在弹窗内容上层；表格化展示，字体字号与列表页一致 */
	.sel-panel {
		position: absolute;
		top: 56px;
		right: 24px;
		width: 400px;
		max-height: 60vh;
		display: flex;
		flex-direction: column;
		background: #fff;
		border: 1px solid #e0e0e0;
		border-radius: 8px;
		box-shadow: 0 6px 24px rgb(0 0 0 / 0.15);
		overflow: hidden;
		z-index: 60;
	}
	.sel-head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		font-weight: 600;
		font-size: 0.9rem;
		padding: 0.6rem 0.8rem;
		border-bottom: 1px solid #f0f0f0;
		flex-shrink: 0;
	}
	.sel-close {
		border: none;
		background: none;
		font-size: 1.1rem;
		color: #999;
		cursor: pointer;
		padding: 0 4px;
	}
	.sel-table-wrap { overflow-y: auto; min-height: 0; }
	.sel-table { width: 100%; border-collapse: collapse; font-size: 0.9rem; }
	.sel-table th {
		font-size: 0.85rem;
		color: #666;
		font-weight: 600;
		background: #f5f7fa;
		text-align: left;
		padding: 0.5rem 0.7rem;
		border-bottom: 1px solid #f0f0f0;
		white-space: nowrap;
		position: sticky;
		top: 0;
		z-index: 1;
	}
	.sel-table td {
		padding: 0.5rem 0.7rem;
		border-bottom: 1px solid #f0f0f0;
		text-align: left;
		white-space: nowrap;
		color: #333;
	}
	.sel-table tbody tr:last-child td { border-bottom: none; }
	.sel-name { max-width: 160px; overflow: hidden; text-overflow: ellipsis; }
	.sel-empty { text-align: center; padding: 1rem; }
	.sel-del {
		border: 1px solid #ffccc7;
		color: #ff4d4f;
		background: #fff;
		border-radius: 4px;
		font-size: 0.8rem;
		padding: 1px 8px;
		cursor: pointer;
	}
	.sel-del:hover { background: #fff2f0; }

	.actions {
		display: flex;
		gap: 0.5rem;
		justify-content: flex-end;
		margin-top: 0.8rem;
		flex-shrink: 0;
	}

	.toast {
		position: absolute;
		top: 10px;
		left: 50%;
		transform: translateX(-50%);
		z-index: 100;
		background: #fff1f0;
		border: 1px solid #ffccc7;
		color: #ff4d4f;
		border-radius: 6px;
		padding: 0.4rem 1rem;
	}
	.error { color: #ff4d4f; }
	.muted { color: #999; }
</style>
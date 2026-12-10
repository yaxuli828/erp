<script>
	import { api, fmtDT } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
	import DataTable from '$lib/DataTable.svelte';
	import Combobox from '$lib/Combobox.svelte';
	import CategoryTreeSelect from '$lib/CategoryTreeSelect.svelte';
	import Pager from '$lib/Pager.svelte';

	let cats = $state([]);
	let products = $state([]);
	let error = $state('');
	// 分类加载与商品加载并发执行，错误提示必须分开：
	// 共享一个变量时，后完成的成功加载会把先完成的 403 提示误清
	let catError = $state('');
	let toast = $state('');
	let toastTimer = null;
	let saving = $state(false);
	// 附加条码子弹窗：点「增加附加条码」链接弹出，独立窗口管理条码列表
	let showBcModal = $state(false);
	// 当前编辑的表单引用：新增/编辑共用同一个子弹窗，bcTarget 指向对应 form
	let bcTarget = $state(null);
	// 关闭子弹窗时过滤空条目：点「+ 添加」但没填内容不算新增一条附加条码
	function closeBc() {
		if (bcTarget) bcTarget.extras = bcTarget.extras.filter((s) => s.trim());
		showBcModal = false;
	}
	let expanded = $state({});
	let selectedId = $state(0);
	let query = $state('');
	let applied = $state('');

	const hasKids = (c) => byParent(c.id).length > 0;
	const byParent = (pid) => tree.filter((c) => c.parent_id === pid);
	const tree = $derived([...cats].sort((a, b) => a.level - b.level || a.id - b.id));
	const roots = $derived(tree.filter((c) => !c.parent_id));

	// 弹窗：新增计重 / 计数商品
	let showAdd = $state(false);
	let addType = $state('count');
	let addForm = $state({ name: '', category_id: 0, unit: '', spec: '', brand: '', barcode: '', extras: [], multi_unit: false, convRows: [] });
	let units = $state([]);
	let unitsOk = $state(false);
	// 按别名显示单位（仅影响下拉展示与选中后回显，存库值始终是单位名本身）
	let addAlias = $state(false);
	let editAlias = $state(false);

	// ---- 分页 ----
	let page = $state(1);
	let pageSize = $state(200);
	const totalPages = $derived(Math.max(1, Math.ceil(products.length / pageSize)));
	const paged = $derived(products.slice((page - 1) * pageSize, page * pageSize));
	// 数据变短（删除/筛选）时钳制页码，防止停在越界页显示空白
	$effect(() => {
		void products.length;
		if (page > totalPages) page = totalPages;
	});

	// 弹窗：编辑商品
	let showEdit = $state(false);
	let editProd = $state(null);
	let editForm = $state({ name: '', category_id: 0, unit: '', spec: '', brand: '', barcode: '', extras: [], multi_unit: false, convRows: [] });
	let editSaving = $state(false);

	const unitItems = $derived(
		units
			.filter((u) => u.unit_type === (addType === 'weight' ? 'weight' : 'count'))
			// 按别名显示：有别名用别名做展示文案，存库值仍是单位名；无别名回退单位名
			.map((u) => ({ value: u.name, label: addAlias && u.alias ? u.alias : u.name, text: addAlias && u.alias ? u.alias : u.name }))
	);
	const editUnitItems = $derived(
		units
			.filter((u) => u.unit_type === (editProd?.product_type === 'weight' ? 'weight' : 'count'))
			.map((u) => ({ value: u.name, label: editAlias && u.alias ? u.alias : u.name, text: editAlias && u.alias ? u.alias : u.name }))
	);

	function loadUnits() {
		unitsOk = false;
		api('/api/units')
			.then((u) => {
				units = u;
				unitsOk = true;
			})
			.catch(() => {
				unitsOk = false;
			});
	}

	const canSearch = $derived(session.can('btn:maintenance:search'));
	const canAddWeight = $derived(session.can('btn:maintenance:create_weight'));
	const canAddCount = $derived(session.can('btn:maintenance:create_count'));

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	async function load() {
		try {
			cats = await api('/api/categories');
			catError = '';
		} catch (e) {
			// 401 由 api.js 统一跳转登录页。
			// 403（如缺 menu:categories 权限）不能回跳首页：守卫会把无首页权限的用户
			// 弹回本页，形成无限重定向；改为页内提示
			catError = e.status === 403 ? '没有查看分类的权限（menu:categories），请联系管理员开通' : e.message;
		}
	}

	// 请求序号：快速切换分类/搜索时丢弃过期响应，避免乱序覆盖
	let prodReqSeq = 0;
	async function loadProducts() {
		const seq = ++prodReqSeq;
		try {
			const params = new URLSearchParams();
			if (selectedId) params.set('category_id', String(selectedId));
			if (applied.trim()) params.set('q', applied.trim());
			const data = await api(`/api/products?${params.toString()}`);
			if (seq !== prodReqSeq) return;
			products = data;
			// 成功后清除旧错误提示，避免误导
			error = '';
		} catch (e) {
			if (seq !== prodReqSeq) return;
			// 同 load()：403 不做跳转（防守卫回弹死循环），页内提示
			error = e.status === 403 ? '没有查看商品的权限，请联系管理员开通' : e.message;
		}
	}

	function selectCat(c) {
		selectedId = selectedId === c.id ? 0 : c.id;
		page = 1;
		loadProducts();
	}

	function startAdd(type) {
		addType = type;
		// 左侧树当前选中的一/二级分类不可挂商品：仅当选中项是三级分类时才预填
		const sel = cats.find((c) => c.id === selectedId);
		addForm = { name: '', category_id: sel && sel.level === 3 ? selectedId : 0, unit: '', spec: '', brand: '', barcode: '', extras: [], multi_unit: false, convRows: [] };
		addAlias = false;
		showAdd = true;
		// 单位下拉需要单位数据；无 menu:units 权限时降级为手输
		loadUnits();
	}

	// 请求序号：快速切换编辑不同商品时丢弃过期响应，避免表单与商品错位
	let editReqSeq = 0;
	async function openEdit(row) {
		const seq = ++editReqSeq;
		showEdit = true;
		editProd = null;
		editAlias = false;
		loadUnits();
		try {
			const prod = await api(`/api/products/${row.id}`);
			if (seq !== editReqSeq) return;
			editProd = prod;
			const bcs = prod.barcodes || [];
			editForm = {
				name: prod.name,
				category_id: prod.category_id,
				unit: prod.unit || '',
				spec: prod.spec || '',
				brand: prod.brand || '',
				barcode: bcs[0] || '',
				extras: bcs.slice(1),
				// 多单位转换链回显：源单位由链上位置推导（首级=基本单位），只回填目标与数值
				multi_unit: !!prod.multi_unit,
				convRows: (prod.units || []).map((u) => ({
					to_unit: u.to_unit || '',
					qty: u.qty ? String(u.qty) : '',
					gross: u.gross_weight != null ? String(u.gross_weight) : '',
					tare: u.tare_weight != null ? String(u.tare_weight) : ''
				}))
			};
		} catch (e) {
			if (seq !== editReqSeq) return;
			showToast(e.message);
			showEdit = false;
		}
	}

	let prodDeleting = false;
	async function deleteProduct() {
		// 在途守卫：请求期间双击会让第二个 DELETE 返回 404，假错误提示覆盖成功提示
		if (prodDeleting) return;
		prodDeleting = true;
		try {
			await api(`/api/products/${editProd.id}`, { method: 'DELETE' });
			showToast('商品已删除');
			showEdit = false;
			await loadProducts();
		} catch (e) {
			showToast(e.message);
		} finally {
			prodDeleting = false;
		}
	}

	async function saveEdit() {
		// 按钮 disabled 不阻断回车触发的隐式提交，守卫防重复请求
		if (editSaving) return;
		if (!editForm.name.trim()) {
			showToast('商品名称不能为空');
			return;
		}
		if (!editForm.category_id) {
			showToast('请选择分类');
			return;
		}
		if (!editForm.unit.trim()) {
			showToast('请选择基本单位');
			return;
		}
		const editConvErr = convError(editForm, editProd.product_type === 'weight');
		if (editConvErr) {
			showToast(editConvErr);
			return;
		}
		editSaving = true;
		try {
			await api(`/api/products/${editProd.id}`, {
				method: 'PUT',
				body: JSON.stringify({
					name: editForm.name,
					category_id: editForm.category_id,
					// 后端 ProductInput 要求 product_type 必填（更新时不改动该字段，但缺省会 422）
					product_type: editProd.product_type,
					unit: editForm.unit,
					spec: editForm.spec,
					brand: editForm.brand,
					barcode: editForm.barcode,
					barcodes: editForm.extras.filter((s) => s.trim()),
					multi_unit: editForm.multi_unit,
					units: convPayload(editForm, editProd.product_type === 'weight')
				})
			});
			showToast('商品已保存');
			showEdit = false;
			await loadProducts();
		} catch (e) {
			showToast(e.message);
		} finally {
			editSaving = false;
		}
	}

	async function saveAdd() {
		// 按钮 disabled 不阻断回车触发的隐式提交，守卫防重复请求
		if (saving) return;
		if (!addForm.name.trim()) {
			showToast('商品名称不能为空');
			return;
		}
		if (!addForm.category_id) {
			showToast('请选择分类');
			return;
		}
		if (!addForm.unit.trim()) {
			showToast('请选择基本单位');
			return;
		}
		const addConvErr = convError(addForm, addType === 'weight');
		if (addConvErr) {
			showToast(addConvErr);
			return;
		}
		saving = true;
		try {
			await api('/api/products', {
				method: 'POST',
				body: JSON.stringify({
					name: addForm.name,
					category_id: addForm.category_id,
					unit: addForm.unit,
					spec: addForm.spec,
					brand: addForm.brand,
					barcode: addForm.barcode,
					barcodes: addForm.extras.filter((s) => s.trim()),
					product_type: addType,
					multi_unit: addForm.multi_unit,
					units: convPayload(addForm, addType === 'weight')
				})
			});
			showToast(addType === 'weight' ? '计重商品已创建' : '计数商品已创建');
			showAdd = false;
			await loadProducts();
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	const typeName = (t) => (t === 'weight' ? '计重' : '计数');

	// ---- 多单位转换链 ----
	// 目标单位候选：计数单位（计重商品首级目标、计数商品各级目标都只能是计数单位；
	// 计重→计重已有内置 base_rate 换算，不允许建立），并排除链中已用单位防重复
	function convItems(form, i) {
		const used = new Set();
		if (form.unit) used.add(form.unit.trim());
		form.convRows.forEach((r, j) => {
			if (j !== i && r.to_unit) used.add(r.to_unit.trim());
		});
		return units
			.filter((u) => u.unit_type === 'count' && !used.has(u.name))
			.map((u) => ({ value: u.name, label: u.name }));
	}

	// 计重首级净重实时预览 = 毛重 - 皮重（皮重留空按 0 处理；与后端口径一致，保存时后端重算落库）
	function convNet(row) {
		const g = parseFloat(row.gross);
		const t = row.tare.trim() === '' ? 0 : parseFloat(row.tare);
		return Number.isFinite(g) && Number.isFinite(t) && g > t ? String(g - t) : '';
	}

	// 保存前校验转换链，返回错误文案（空串 = 通过）；与后端 validate_unit_chain 同口径
	function convError(form, isWeight) {
		if (!form.multi_unit) return '';
		if (!form.unit.trim()) return '请先选择基本单位';
		if (!form.convRows.length) return '请至少添加一级转换';
		const names = [form.unit.trim()];
		for (let i = 0; i < form.convRows.length; i++) {
			const r = form.convRows[i];
			if (!r.to_unit.trim()) return `第 ${i + 1} 级转换请选择目标单位`;
			names.push(r.to_unit.trim());
			if (isWeight && i === 0) {
				const g = parseFloat(r.gross);
				// 皮重留空 = 0（净重即毛重）；填了则须为不小于 0 的数值
				const t = r.tare.trim() === '' ? 0 : parseFloat(r.tare);
				if (!(g > 0)) return '毛重须大于 0';
				if (!Number.isFinite(t) || t < 0) return '皮重须为不小于 0 的数值';
				if (!(g > t)) return '毛重须大于皮重';
			} else if (!(parseFloat(r.qty) > 0)) {
				return `第 ${i + 1} 级转换的数量须大于 0`;
			}
		}
		if (new Set(names).size !== names.length) return '转换链中单位重复';
		return '';
	}

	// 提交载荷：源单位由后端按链上位置推导（首级=基本单位，后续=上一级目标），只传目标与数值
	function convPayload(form, isWeight) {
		if (!form.multi_unit) return [];
		return form.convRows.map((r, i) =>
			isWeight && i === 0
				? { to_unit: r.to_unit.trim(), gross_weight: parseFloat(r.gross), tare_weight: r.tare.trim() === '' ? 0 : parseFloat(r.tare) }
				: { to_unit: r.to_unit.trim(), qty: parseFloat(r.qty) }
		);
	}

	// 列宽为百分比（配合 DataTable fixed 模式）：合计 100%，按单元格内容实际宽度分配——
	// 条码显示齐全、人名列够四字中文、时间列显示到分钟（16 字符）不浪费空间
	const PROD_COLUMNS = [
		{ key: 'code', label: '商品编码', width: '10%' },
		{ key: 'name', label: '商品名称', width: '12.5%' },
		{ key: 'category_name', label: '分类', width: '8%' },
		{ key: 'product_type', label: '类型', width: '5.5%', center: true },
		{ key: 'unit', label: '基本单位', width: '5.5%' },
		{ key: 'spec', label: '规格', width: '7.5%' },
		{ key: 'brand', label: '品牌', width: '5.5%' },
		{ key: 'multi_unit', label: '多单位', width: '5%', center: true },
		{ key: 'barcode', label: '条码', width: '10.5%' },
		{ key: 'created_by', label: '建立人', width: '6%' },
		{ key: 'created_at', label: '建立时间', width: '11%' },
		{ key: 'updated_by', label: '修改人', width: '6%' },
		{ key: 'updated_at', label: '最后修改时间', width: '10%' }
	];

	load();
	loadProducts();
</script>

{#snippet prodCell({ row, col })}
	{#if col.key === 'product_type'}
		<span class="tag {row.product_type === 'weight' ? 'tag-w' : 'tag-c'}">{typeName(row.product_type)}</span>
	{:else if col.key === 'code'}
		{#if session.can('btn:maintenance:update')}
			<button type="button" class="codelink" onclick={() => openEdit(row)}>{row.code || '-'}</button>
		{:else}
			{row.code || '-'}
		{/if}
	{:else if col.key === 'name'}{row.name}
	{:else if col.key === 'category_name'}{row.category_name || '-'}
	{:else if col.key === 'unit'}{row.unit || '-'}
	{:else if col.key === 'spec'}{row.spec || '-'}
	{:else if col.key === 'brand'}{row.brand || '-'}
	{:else if col.key === 'multi_unit'}
		<span class="tag {row.multi_unit ? 'tag-c' : 'tag-n'}">{row.multi_unit ? '是' : '否'}</span>
	{:else if col.key === 'barcode'}
		{row.barcode || '-'}
		{#if row.extra_count > 0}<span class="bc-more" title="另有 {row.extra_count} 条附加条码">+{row.extra_count}</span>{/if}
	{:else if col.key === 'created_by'}{row.created_by || '-'}
	{:else if col.key === 'created_at'}{fmtDT(row.created_at)}
	{:else if col.key === 'updated_by'}{row.updated_by || '-'}
	{:else if col.key === 'updated_at'}{fmtDT(row.updated_at)}
	{/if}
{/snippet}

{#snippet convEditor(form, isWeight)}
	{#if form.multi_unit}
		<div class="conv-panel">
			<div class="conv-head">
				<span class="conv-title">{isWeight ? '单位转换链（首级填毛重/皮重，净重自动算）' : '单位转换链（每级填数量倍数）'}</span>
				<button type="button" class="conv-add" onclick={() => form.convRows.push({ to_unit: '', qty: '', gross: '', tare: '' })}>+ 添加转换</button>
			</div>
			<table class="conv-table">
				<thead>
					<tr>
						<th>基本单位</th>
						<th title="1 个目标单位 = N 个基本单位（左侧单位）">数量</th>
						<th>目标单位</th>
						<th>毛重</th>
						<th>皮重</th>
						<th>净重</th>
						<th>操作</th>
					</tr>
				</thead>
				<tbody>
					{#each form.convRows as row, i (i)}
						<tr>
							<td>{i === 0 ? (form.unit || '—') : (form.convRows[i - 1].to_unit || '—')}</td>
							{#if isWeight && i === 0}
								<td class="conv-na">-</td>
							{:else}
								<td><input bind:value={row.qty} placeholder="0" /></td>
							{/if}
							<td class="conv-td-to">
								{#if unitsOk}
									<Combobox items={convItems(form, i)} bind:value={row.to_unit} placeholder="目标单位" />
								{:else}
									<input bind:value={row.to_unit} placeholder="目标单位" />
								{/if}
							</td>
							{#if isWeight && i === 0}
								<td><input bind:value={row.gross} placeholder="0" /></td>
								<td><input bind:value={row.tare} placeholder="0" title="可留空，缺省按 0 计算" /></td>
								<td class="conv-net">{convNet(row) || '-'}</td>
							{:else}
								<td class="conv-na">-</td>
								<td class="conv-na">-</td>
								<td class="conv-na">-</td>
							{/if}
							<td><button type="button" class="conv-del" onclick={() => form.convRows.splice(i, 1)}>删除</button></td>
						</tr>
					{:else}
						<tr><td colspan="7" class="conv-empty">暂无转换，点击右上角「添加转换」新增一级</td></tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
{/snippet}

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
			{:else}
				<span class="tspacer"></span>
			{/if}
			<button type="button" class="tname" onclick={() => selectCat(c)}>{c.name}</button>
		</div>
		{#if expanded[c.id]}
			{#each byParent(c.id) as ch (ch.id)}
				{@render node(ch)}
			{/each}
		{/if}
	{/snippet}

<div class="page-head">
	<h1>商品维护</h1>

	{#if catError}<p class="error">{catError}</p>{/if}
	{#if error}<p class="error">{error}</p>{/if}
	{#if toast && !showAdd}<div class="toast" role="alert">{toast}</div>{/if}

	<div class="toolbar">
	{#if canSearch}
		<div class="search">
			<input
				placeholder="搜索商品名称 / 条码 / 规格"
				bind:value={query}
				onkeydown={(e) => e.key === 'Enter' && (applied = query, (page = 1), loadProducts())}
			/>
			<button class="search-btn" onclick={() => { applied = query; page = 1; loadProducts(); }} aria-label="搜索" title="搜索">
				<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
					<circle cx="11" cy="11" r="7" /><line x1="16.5" y1="16.5" x2="21" y2="21" />
				</svg>
			</button>
		</div>
	{:else}
		<span></span>
	{/if}
	{#if canAddWeight || canAddCount}
		<div class="adddd">
			<button class="primary">新增商品 ▾</button>
			<div class="dd-menu">
				{#if canAddWeight}
					<button type="button" onclick={() => startAdd('weight')}>新增计重商品</button>
				{/if}
				{#if canAddCount}
					<button type="button" onclick={() => startAdd('count')}>新增计数商品</button>
				{/if}
			</div>
		</div>
	{/if}
	</div>
</div>

<div class="split">
	<div class="left-card table-card">
		<div class="left-head">
			<span class="cb-title">分类树</span>
		</div>
		<div class="tree">
			<div class="tnode lv0" class:sel={selectedId === 0}>
				<span class="tspacer"></span>
				<button type="button" class="tname all" onclick={() => { selectedId = 0; page = 1; loadProducts(); }}>全部分类</button>
			</div>
			{#each roots as r (r.id)}
				{@render node(r)}
			{:else}
				<span class="muted" style="padding: 0.5rem;">暂无分类</span>
			{/each}
		</div>
	</div>

	<div class="right-card">
		<DataTable
			columns={PROD_COLUMNS}
			rows={paged}
			storageKey="products"
			colsPerm="btn:maintenance:cols"
			fixed
			indexOffset={(page - 1) * pageSize}
			emptyText={applied
				? '未找到匹配的商品'
				: selectedId
					? '该分类下暂无商品，点击右上角新增'
					: '暂无商品，点击右上角新增'}
			renderCell={prodCell}
		/>
	</div>
</div>

<Pager bind:page bind:pageSize total={products.length} />

{#if showEdit}
	<div class="overlay" onclick={() => (showEdit = false)} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>编辑商品 {editProd?.code ?? ''}</h2>
			{#if editProd}
				<form onsubmit={(e) => { e.preventDefault(); saveEdit(); }}>
					<div class="ptype-row">
						<span class="ptype-label">商品类型</span>
						<span class="tag {editProd.product_type === 'weight' ? 'tag-w' : 'tag-c'}">
							{editProd.product_type === 'weight' ? '计重' : '计数'}（创建后不可改）
						</span>
					</div>
					<div class="form-grid">
						<label>商品名称 *<input bind:value={editForm.name} autocomplete="off" /></label>
						<label>所属分类 *
							<CategoryTreeSelect cats={tree} bind:value={editForm.category_id} placeholder="选择分类（仅三级可选）" />
						</label>
						<!-- 基本单位标签与其余字段对齐（沿用 .modal label 样式）；开关绝对定位到标签行右端，不占文档流 -->
						<div class="grid-cell">
							<label class="unit-label">基本单位 *
								{#if unitsOk}
									<Combobox items={editUnitItems} bind:value={editForm.unit} placeholder="搜索并选择单位" />
								{:else}
									<input bind:value={editForm.unit} />
								{/if}
							</label>
							<div class="unit-sw-row">
								<label class="mu-switch">
									<input type="checkbox" bind:checked={editAlias} />
									按别名显示单位
								</label>
								<label class="mu-switch mu-float">
									<input type="checkbox" bind:checked={editForm.multi_unit} />
									开启多单位
								</label>
							</div>
						</div>
						<label>规格<input bind:value={editForm.spec} /></label>
						<label>品牌<input bind:value={editForm.brand} placeholder="可留空" /></label>
						<!-- 主条码标签与其余字段对齐；附加条码入口绝对定位浮在标签行右端（与基本单位/开启多单位同模式） -->
						<div class="grid-cell">
							<label>主条码<input bind:value={editForm.barcode} placeholder="可留空" /></label>
							<button type="button" class="bc-toggle bc-float" onclick={() => { bcTarget = editForm; showBcModal = true; }}>增加附加条码{editForm.extras.length ? `（${editForm.extras.length}）` : ''}</button>
						</div>
					</div>
					{@render convEditor(editForm, editProd?.product_type === 'weight')}
					<div class="actions">
						{#if session.can('btn:maintenance:delete')}
							<button type="button" class="danger" onclick={deleteProduct}>删除商品</button>
						{/if}
						<span class="spacer"></span>
						<button type="button" onclick={() => (showEdit = false)}>取消</button>
						<button type="submit" class="primary" disabled={editSaving}>{editSaving ? '保存中…' : '保存'}</button>
					</div>
				</form>
			{/if}
		</div>
	</div>
{/if}

{#if showAdd}
	<div class="overlay" onclick={() => (showAdd = false)} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>{addType === 'weight' ? '新增计重商品' : '新增计数商品'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveAdd(); }}>
				<div class="form-grid">
					<label>商品名称 *<input bind:value={addForm.name} autocomplete="off" /></label>
					<label>所属分类 *
						<CategoryTreeSelect cats={tree} bind:value={addForm.category_id} placeholder="选择分类（仅三级可选）" />
					</label>
					<!-- 基本单位标签与其余字段对齐（沿用 .modal label 样式）；「按别名显示单位」在标签行右端、「开启多单位」靠最右，均不占文档流 -->
					<div class="grid-cell">
						<label class="unit-label">基本单位 *
							{#if unitsOk}
								<Combobox items={unitItems} bind:value={addForm.unit} placeholder="搜索并选择单位" />
							{:else}
								<input bind:value={addForm.unit} placeholder={addType === 'weight' ? '如 kg（需为计重单位）' : '如 个（需为计数单位）'} />
							{/if}
						</label>
						<div class="unit-sw-row">
							<label class="mu-switch">
								<input type="checkbox" bind:checked={addAlias} />
								按别名显示单位
							</label>
							<label class="mu-switch mu-float">
								<input type="checkbox" bind:checked={addForm.multi_unit} />
								开启多单位
							</label>
						</div>
					</div>
					<label>规格<input bind:value={addForm.spec} /></label>
					<label>品牌<input bind:value={addForm.brand} placeholder="可留空" /></label>
					<!-- 主条码标签与其余字段对齐；附加条码入口绝对定位浮在标签行右端（与基本单位/开启多单位同模式） -->
					<div class="grid-cell">
						<label>主条码<input bind:value={addForm.barcode} placeholder="可留空" /></label>
						<button type="button" class="bc-toggle bc-float" onclick={() => { bcTarget = addForm; showBcModal = true; }}>增加附加条码{addForm.extras.length ? `（${addForm.extras.length}）` : ''}</button>
					</div>
				</div>
				{@render convEditor(addForm, addType === 'weight')}
				<div class="actions">
					<button type="button" onclick={() => (showAdd = false)}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showBcModal && bcTarget}
	<!-- 附加条码子弹窗：叠在主弹窗之上，z-index 更高；点遮罩或关闭按钮收回 -->
	<div class="overlay bc-overlay" onclick={closeBc} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal bc-modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>附加条码</h2>
			{#each bcTarget.extras as _bc, i (i)}
				<div class="bc-row">
					<input bind:value={bcTarget.extras[i]} placeholder={`附加条码 ${i + 1}`} />
					<button type="button" onclick={() => bcTarget.extras.splice(i, 1)}>删</button>
				</div>
			{/each}
			<button type="button" class="bc-add" onclick={() => bcTarget.extras.push('')}>+ 添加</button>
			<div class="actions">
				<span class="spacer"></span>
				<button type="button" class="primary" onclick={closeBc}>完成</button>
			</div>
		</div>
	</div>
{/if}

<style>
	/* 页头固定：nav 改 fixed 脱离文档流，内容区留出 nav 高度；标题/搜索/操作行无背景 */
	.page-head {
		padding-top: 0.2rem;
	}
	h1 { font-size: 1.4rem; margin: 0 0 0.4rem; }
	.toolbar { display: flex; gap: 0.8rem; align-items: center; justify-content: space-between; margin-bottom: 1rem; }
	.search { position: relative; display: flex; align-items: center; }
	.search input { width: 260px; padding: 0.45rem 2.2rem 0.45rem 0.7rem; border: 1px solid #ccc; border-radius: 4px; }
	.search input:focus { outline: none; border-color: #1677ff; }
	.search-btn { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: flex; align-items: center; }
	.search-btn:hover { color: #1677ff; }
	/* 新增商品下拉：按钮与菜单同宽 */
	.adddd { position: relative; display: inline-flex; width: 140px; }
	.adddd > button { width: 100%; text-align: center; }
	.adddd .dd-menu { display: none; position: absolute; top: calc(100% + 2px); left: 0; width: 100%; background: #fff; border: 1px solid #e5e6eb; border-radius: 4px; box-shadow: 0 2px 8px rgb(0 0 0 / 0.15); padding: 0.3rem 0; z-index: 20; }
	.adddd:hover .dd-menu { display: block; }
	.adddd::after { content: ''; position: absolute; top: 100%; left: 0; width: 100%; height: 2px; }
	.dd-menu button { display: block; width: 100%; text-align: left; padding: 0.45rem 0.9rem; border: none; background: none; border-radius: 0; color: #333; }
	.dd-menu button:hover { background: #f2f6ff; color: #1677ff; }
	/* 260px 预留与其余列表页一致：页头 + 分页条 + 主内容内边距，保证整页不出现垂直滚动条 */
	.split { display: flex; gap: 1rem; align-items: stretch; height: calc(100vh - 260px); min-height: 360px; }
	/* 固定宽度（较此前缩小约 30%），多余空间留给右侧列表；超长分类名省略号显示 */
	.left-card { width: 120px; flex-shrink: 0; padding: 0.8rem; display: flex; flex-direction: column; min-height: 0; }
	.left-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.5rem; flex-shrink: 0; }
	.cb-title { font-size: 0.85rem; color: #333; font-weight: 600; }
	.tree { flex: 1; overflow-y: auto; min-height: 0; }
	.tnode.lv1 { margin-left: 0; }
	.tnode.lv2 { margin-left: 8px; }
	.tnode.lv3 { margin-left: 16px; }
	.tnode { display: flex; align-items: center; gap: 0.4rem; padding-top: 0.35rem; padding-bottom: 0.35rem; padding-right: 0.4rem; font-size: 0.88rem; color: #333; cursor: pointer; border-radius: 0; }
	.tnode.sel > .tname { color: #1677ff; font-weight: 600; }
	.ttoggle { background: none; border: none; padding: 0; margin-right: 0.35rem; cursor: pointer; color: #666; display: flex; align-items: center; flex-shrink: 0; }
	.ttoggle:hover { color: #1677ff; }
	.tspacer { width: 14px; margin-right: 0.35rem; flex-shrink: 0; }
	.tname { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: left; background: none; border: none; padding: 0; font: inherit; color: inherit; cursor: pointer; }
	.tname:hover { color: #1677ff; }
	.tname.all { font-weight: 600; }
	.right-card { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; overflow: hidden; }
	/* 列表内部滚动：表头吸在卡片顶部，滚动条只在右侧列表内 */
	.right-card :global(.table-card) { flex: 1; min-height: 0; display: flex; flex-direction: column; }
	.right-card :global(.table-scroll) { flex: 1; min-height: 0; overflow-y: auto; }
	.right-card :global(thead th) { position: sticky; top: 0; z-index: 2; background: #fff; }
	/* 类型/多单位列：表头与单元格内容水平居中（标签列） */
	.right-card :global(td.c-center) { text-align: center; }
	.right-card :global(th.c-center) { text-align: center; }
	.codelink { background: none; border: none; padding: 0; color: #1677ff; text-decoration: underline; cursor: pointer; font: inherit; }
	.codelink:hover { color: #4096ff; }
	.tag { display: inline-block; padding: 0.1rem 0.5rem; border-radius: 3px; font-size: 13px; }
	.tag-w { background: #e6f4ff; color: #1677ff; }
	.tag-c { background: #f6ffed; color: #52c41a; }
	.tag-n { background: #f5f5f5; color: #999; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	button:disabled { opacity: 0.6; cursor: default; }
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #ff4d4f; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	/* 弹窗加宽：上半横排字段 + 下半转换链表格；内容超高时弹窗内滚动 */
	.modal { position: relative; background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: min(760px, 94vw); max-height: 88vh; overflow-y: auto; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.modal input, .modal select { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.modal input:focus, .modal select:focus { outline: none; border-color: #1677ff; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; align-items: center; margin-top: 0.8rem; }
	.modal .actions .spacer { flex: 1; }
	button.danger { background: #fff; border-color: #d9d9d9; color: #ff4d4f; }
	/* 编辑弹窗商品类型行：只读 tag，放在字段网格上方 */
	.ptype-row { display: flex; align-items: center; gap: 0.5rem; margin-bottom: 0.7rem; }
	.ptype-label { font-size: 0.85rem; color: #666; }
	/* 上半区字段：两列网格横排（名称|分类、基本单位|规格、品牌|主条码） */
	.form-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 0 1rem; }
	/* 基本单位格：标签/输入框沿用 .modal label 统一样式（与名称/品牌对齐）；
	   开关绝对定位浮在标签行右端，不占文档流、不挤压字段 */
	.grid-cell { position: relative; }
	.grid-cell .mu-float { position: absolute; top: 0; right: 0; margin-bottom: 0; }
	/* 基本单位标签行的开关组：「按别名显示单位」在左、「开启多单位」靠最右，整行绝对定位浮于标签行右端 */
	.unit-sw-row { position: absolute; top: 0; right: 0; display: flex; gap: 0.8rem; }
	.unit-sw-row .mu-switch { margin-bottom: 0; }
	.bc-group { display: flex; flex-direction: column; }
	/* 附加条码入口：绝对定位浮在主条码标签行右端（与基本单位/开启多单位同模式），蓝色下划线 */
	.bc-float { position: absolute; top: 0; right: 0; padding: 0; border: none; background: none; color: #1677ff; font-size: 0.85rem; text-decoration: underline; cursor: pointer; white-space: nowrap; }
	.bc-float:hover { color: #4096ff; }
	/* 附加条码子弹窗：叠在主弹窗（z-index 50）之上 */
	.bc-overlay { z-index: 60; }
	.bc-modal { width: 420px; }
	.bc-title { display: block; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.bc-row { display: flex; gap: 0.5rem; align-items: center; margin-bottom: 0.6rem; }
	.bc-row input { flex: 1; width: 100%; padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.bc-row input:focus { outline: none; border-color: #1677ff; }
	.bc-row button { padding: 0.4rem 0.7rem; border: 1px solid #ccc; border-radius: 4px; background: #fff; color: #ff4d4f; cursor: pointer; }
	.bc-add { align-self: flex-start; padding: 0.2rem 0.6rem; font-size: 0.8rem; color: #1677ff; border-color: #91caff; background: #fff; }
	.bc-more { color: #999; font-size: 13px; margin-left: 0.25rem; }
	/* 多单位开关（弹窗内）+ 转换链面板：头部标题 + 右上角添加按钮，下方列表式表格 */
	/* 提权盖过 .modal label 的竖排布局：开关须横排（勾选框在左、文字在右） */
	.modal .mu-switch { flex-direction: row; align-items: center; gap: 0.4rem; cursor: pointer; color: #333; margin-bottom: 0.6rem; }
	.modal .mu-switch input { width: auto; margin: 0; }
	.conv-panel { border: 1px dashed #d9d9d9; border-radius: 4px; background: #fafafa; padding: 0.6rem 0.7rem; margin-bottom: 0.6rem; }
	.conv-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.5rem; }
	.conv-title { font-size: 0.8rem; color: #666; }
	.conv-add { padding: 0.2rem 0.6rem; font-size: 0.8rem; color: #1677ff; border-color: #91caff; background: #fff; }
	.conv-table { width: 100%; border-collapse: collapse; background: #fff; border: 1px solid #e5e6eb; border-radius: 4px; }
	.conv-table th { background: #f5f7fa; color: #666; font-weight: 600; font-size: 13px; text-align: left; padding: 0.4rem 0.5rem; border-bottom: 1px solid #e5e6eb; white-space: nowrap; }
	.conv-table td { padding: 0.35rem 0.5rem; border-bottom: 1px solid #f0f0f0; font-size: 0.85rem; color: #333; white-space: nowrap; }
	.conv-table tbody tr:last-child td { border-bottom: none; }
	.conv-td-to { min-width: 130px; }
	.conv-table td input { width: 72px; padding: 0.3rem 0.4rem; border: 1px solid #ccc; border-radius: 4px; }
	.conv-table td input:focus { outline: none; border-color: #1677ff; }
	.conv-net { color: #1677ff; }
	.conv-na { color: #ccc; text-align: center; }
	.conv-empty { text-align: center; color: #999; padding: 0.8rem 0.5rem; }
	.conv-del { padding: 0.2rem 0.6rem; font-size: 0.8rem; color: #ff4d4f; background: #fff; border-color: #d9d9d9; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
	.modal .toast { position: absolute; top: 10px; }
</style>
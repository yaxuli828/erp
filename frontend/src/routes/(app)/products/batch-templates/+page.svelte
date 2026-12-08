<script>
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
	import DataTable from '$lib/DataTable.svelte';
	import Combobox from '$lib/Combobox.svelte';
	import ProductPickerModal from '$lib/ProductPickerModal.svelte';

	let list = $state([]);
	let query = $state('');
	let applied = $state('');
	let error = $state('');
	let toast = $state('');
	let toastTimer = null;
	let saving = $state(false);

	// 属性类型（与后端 attr_type ENUM 一致）；Combobox 需要 [{value,label}] 结构
	const ATTR_TYPES = [
		{ value: 'text', label: '短文本' },
		{ value: 'textarea', label: '多行文本' },
		{ value: 'enum', label: '枚举单选' },
		{ value: 'image', label: '图片' },
		{ value: 'video', label: '视频' }
	];

	// ---- 新增/编辑弹窗 ----
	let showForm = $state(false);
	let editId = $state(0);
	let form = $state({ name: '', remark: '' });
	let attrs = $state([]);
	let detailLoading = $state(false);
	let detailFailed = $state(false);
	let attrUid = 1;

	// ---- 绑定商品（公共组件 ProductPickerModal）----
	let showPicker = $state(false);
	let bindTpl = $state({ id: 0, name: '' });
	let pickerInit = $state({ selected: [], disabledIds: new Set() });
	let pickerReqSeq = 0;

	const PAGE_SIZES = [100, 300, 500, 800];
	let page = $state(1);
	let pageSize = $state(100);

	const COLUMNS = [
		{ key: 'name', label: '名称' },
		{ key: 'remark', label: '备注' },
		{ key: 'attr_count', label: '属性数' },
		{ key: 'bound_count', label: '绑定商品数' },
		{ key: 'created_by', label: '建立人' },
		{ key: 'created_at', label: '建立时间' },
		{ key: 'updated_by', label: '修改人' },
		{ key: 'updated_at', label: '最后修改时间' },
		{ key: 'ops', label: '操作', fixedLast: true }
	];

	const visible = $derived(
		list.filter((t) => {
			const q = applied.trim();
			if (!q) return true;
			return t.name.includes(q);
		})
	);
	const totalPages = $derived(Math.max(1, Math.ceil(visible.length / pageSize)));
	const paged = $derived(visible.slice((page - 1) * pageSize, page * pageSize));

	// 删除后列表变短时钳制页码，防止停在越界页显示空白
	$effect(() => {
		if (page > totalPages) page = totalPages;
	});

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	function doSearch() {
		applied = query;
		page = 1;
	}

	async function load() {
		try {
			list = await api('/api/batch-templates');
			error = '';
		} catch (e) {
			// 401 由 api.js 统一跳转登录页；403 不回跳首页（守卫死循环），页内提示
			error = e.status === 403 ? '没有查看批次模版的权限，请联系管理员开通' : e.message;
		}
	}

	// ---- 属性编辑 ----
	function newAttr() {
		return { uid: attrUid++, name: '', attr_type: 'text', is_required: false, default_value: '', options: [], optionInput: '' };
	}

	function addAttr() {
		attrs = [...attrs, newAttr()];
	}

	function removeAttr(i) {
		attrs = attrs.filter((_, x) => x !== i);
	}

	function moveAttr(i, dir) {
		const j = i + dir;
		if (j < 0 || j >= attrs.length) return;
		const next = [...attrs];
		[next[i], next[j]] = [next[j], next[i]];
		attrs = next;
	}

	// 类型切换时清掉不再适用的默认值（后端会对 image/video 默认值 400、enum 默认值须命中候选值）
	function onTypeChange(a) {
		if (a.attr_type === 'image' || a.attr_type === 'video') {
			a.default_value = '';
		} else if (a.attr_type === 'enum' && a.default_value && !a.options.includes(a.default_value)) {
			a.default_value = '';
		}
	}

	// 枚举候选值：逐个添加（需求确认：不用逗号分隔）；ci 口径去重与后端一致
	function addOption(a) {
		const v = a.optionInput.trim();
		if (!v) return;
		if ([...v].length > 64) {
			showToast('枚举候选值最长 64 位');
			return;
		}
		if (a.options.some((o) => o.toLowerCase() === v.toLowerCase())) {
			showToast(`候选值「${v}」重复`);
			return;
		}
		a.options = [...a.options, v];
		a.optionInput = '';
	}

	function removeOption(a, i) {
		const next = a.options.filter((_, x) => x !== i);
		a.options = next;
		if (a.default_value && !next.includes(a.default_value)) a.default_value = '';
	}

	function moveOption(a, i, dir) {
		const j = i + dir;
		if (j < 0 || j >= a.options.length) return;
		const next = [...a.options];
		[next[i], next[j]] = [next[j], next[i]];
		a.options = next;
	}

	// ---- 新增/编辑 ----
	function startCreate() {
		editId = 0;
		form = { name: '', remark: '' };
		attrs = [];
		detailLoading = false;
		detailFailed = false;
		showForm = true;
	}

	// 请求序号：快速连点多个模版的"编辑"时，丢弃过期响应，避免 attrs 错位保存
	let editReqSeq = 0;
	async function startEdit(t) {
		const seq = ++editReqSeq;
		editId = t.id;
		form = { name: t.name, remark: t.remark || '' };
		attrs = [];
		detailFailed = false;
		detailLoading = true;
		showForm = true;
		try {
			const d = await api(`/api/batch-templates/${t.id}`);
			if (seq !== editReqSeq) return;
			form = { name: d.name, remark: d.remark || '' };
			attrs = d.attrs.map((a) => ({
				uid: attrUid++,
				name: a.name,
				attr_type: a.attr_type,
				is_required: !!a.is_required,
				default_value: a.default_value ?? '',
				options: [...a.options],
				optionInput: ''
			}));
		} catch (e) {
			if (seq !== editReqSeq) return;
			// 详情加载失败：保持弹窗打开但禁止保存——PUT 是属性全量替换，空 attrs 会误清空
			detailFailed = true;
			showToast(e.message);
		} finally {
			if (seq === editReqSeq) detailLoading = false;
		}
	}

	// 复制模版：拉取源模版详情后以"新增"表单打开（editId=0 → 保存走 POST 创建新模版），
	// 名称加" 副本"后缀（模版名唯一，重名保存会被后端 400 拦下）；绑定关系不复制（新模版天然不绑定商品）
	async function copyTpl(t) {
		const seq = ++editReqSeq;
		editId = 0;
		form = { name: `${t.name} 副本`, remark: t.remark || '' };
		attrs = [];
		detailFailed = false;
		detailLoading = true;
		showForm = true;
		try {
			const d = await api(`/api/batch-templates/${t.id}`);
			if (seq !== editReqSeq) return;
			form = { name: `${t.name} 副本`, remark: d.remark || '' };
			attrs = d.attrs.map((a) => ({
				uid: attrUid++,
				name: a.name,
				attr_type: a.attr_type,
				is_required: !!a.is_required,
				default_value: a.default_value ?? '',
				options: [...a.options],
				optionInput: ''
			}));
		} catch (e) {
			if (seq !== editReqSeq) return;
			// 详情加载失败：禁止保存（此时 attrs 为空，保存会以空属性创建错误模版）
			detailFailed = true;
			showToast(e.message);
		} finally {
			if (seq === editReqSeq) detailLoading = false;
		}
	}

	function closeForm() {
		showForm = false;
		toast = '';
	}

	// 保存前预检（与后端 validate 同序同文案；长度按码点 [...s].length 对齐 chars().count()）
	function validateForm() {
		const name = form.name.trim();
		if (!name) return '模版名称不能为空';
		if ([...name].length > 64) return '模版名称最长 64 位';
		if ([...form.remark.trim()].length > 255) return '备注最长 255 位';
		const seen = new Set();
		for (let i = 0; i < attrs.length; i++) {
			const a = attrs[i];
			const tag = `第 ${i + 1} 个属性`;
			const n = a.name.trim();
			if (!n) return `${tag}：属性名不能为空`;
			if ([...n].length > 64) return `${tag}：属性名最长 64 位`;
			// 库为 ci 排序规则（大小写不敏感），查重按小写归一
			const key = n.toLowerCase();
			if (seen.has(key)) return `${tag}：属性名「${n}」重复`;
			seen.add(key);
			const optSeen = new Set();
			for (const o of a.options) {
				const v = o.trim();
				if (!v) return `${tag}：枚举候选值不能为空`;
				if ([...v].length > 64) return `${tag}：枚举候选值最长 64 位`;
				const ok = v.toLowerCase();
				if (optSeen.has(ok)) return `${tag}：候选值「${v}」重复`;
				optSeen.add(ok);
			}
			if (a.attr_type === 'enum' && a.options.length === 0) {
				return `${tag}：枚举属性至少需要一个候选值`;
			}
			const dv = (a.default_value || '').trim();
			if (dv) {
				if ([...dv].length > 255) return `${tag}：默认值最长 255 位`;
				if (a.attr_type === 'image' || a.attr_type === 'video') {
					return `${tag}：图片/视频类型不支持默认值`;
				}
				if (a.attr_type === 'enum' && !a.options.some((o) => o.trim() === dv)) {
					return `${tag}：默认值必须是候选值之一`;
				}
			}
		}
		return '';
	}

	async function save() {
		// 按钮 disabled 不阻断回车触发的隐式提交，守卫防重复请求
		if (saving) return;
		if (detailFailed) {
			showToast('模版详情加载失败，为避免误清空属性，本次保存已取消');
			return;
		}
		const err = validateForm();
		if (err) {
			showToast(err);
			return;
		}
		saving = true;
		try {
			const body = JSON.stringify({
				name: form.name.trim(),
				remark: form.remark.trim(),
				attrs: attrs.map((a) => ({
					name: a.name.trim(),
					attr_type: a.attr_type,
					is_required: !!a.is_required,
					default_value: (a.default_value || '').trim() || null,
					options: a.options.map((o) => o.trim())
				}))
			});
			if (editId) await api(`/api/batch-templates/${editId}`, { method: 'PUT', body });
			else await api('/api/batch-templates', { method: 'POST', body });
			showForm = false;
			toast = '';
			await load();
			showToast(editId ? '模版已更新' : '模版已创建');
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	let tplDeleting = false;
	async function remove(t) {
		// 在途守卫：请求期间双击会让第二个 DELETE 返回 404，假错误提示覆盖成功提示
		if (tplDeleting) return;
		tplDeleting = true;
		try {
			await api(`/api/batch-templates/${t.id}`, { method: 'DELETE' });
			showToast('模版已删除');
			await load();
		} catch (e) {
			// 删除保护（已绑定商品）的 400 文案直接展示
			showToast(e.message);
		} finally {
			tplDeleting = false;
		}
	}

	// ---- 绑定商品（ProductPickerModal）----
	// 打开选择器前拉取模版绑定商品列表（带 bound_template_id 标记），构造：
	// selected = 本模版已绑 id；disabledIds = 他模版占用 id；selectedInfo = 已绑商品信息（已选面板回显名称/单位用）；
	// 请求序号防快速切换模版时过期响应错位
	async function openBind(t) {
		const seq = ++pickerReqSeq;
		bindTpl = { id: t.id, name: t.name };
		pickerInit = { selected: [], disabledIds: new Set(), selectedInfo: {} };
		try {
			const rows = await api(`/api/batch-templates/${t.id}/products`);
			if (seq !== pickerReqSeq) return;
			const mine = rows.filter((p) => p.bound_template_id === t.id);
			const selected = mine.map((p) => p.id);
			const disabledIds = new Set(
				rows.filter((p) => p.bound_template_id && p.bound_template_id !== t.id).map((p) => p.id)
			);
			const selectedInfo = {};
			for (const p of mine) selectedInfo[p.id] = { name: p.name, code: p.code, unit: p.unit };
			pickerInit = { selected, disabledIds, selectedInfo };
			showPicker = true;
		} catch (e) {
			if (seq !== pickerReqSeq) return;
			showToast(e.message);
		}
	}

	// 确定回调：PUT 全量保存绑定；成功关窗刷新列表，失败抛错由组件保持弹窗并提示
	async function saveBind(ids) {
		await api(`/api/batch-templates/${bindTpl.id}/products`, {
			method: 'PUT',
			body: JSON.stringify({ product_ids: ids })
		});
		showPicker = false;
		await load();
		showToast('绑定已更新');
	}

	load();
</script>

{#snippet cell({ row, col })}
	{#if col.key === 'name'}{row.name}
	{:else if col.key === 'remark'}{row.remark || '-'}
	{:else if col.key === 'ops'}
		{#if session.can('btn:batch_template:create')}
			<button onclick={() => copyTpl(row)}>复制</button>
		{/if}
		{#if session.can('btn:batch_template:update')}
			<button onclick={() => startEdit(row)}>编辑</button>
		{/if}
		{#if session.can('btn:batch_template:bind')}
			<button onclick={() => openBind(row)}>绑定商品</button>
		{/if}
		{#if session.can('btn:batch_template:delete')}
			<button class="danger" onclick={() => remove(row)}>删除</button>
		{/if}
	{:else}{row[col.key]}
	{/if}
{/snippet}

<div class="page-head">
	<h1>批次模版</h1>

	{#if error}<p class="error">{error}</p>{/if}
	{#if toast && !showForm}<div class="toast" role="alert">{toast}</div>{/if}

	<div class="toolbar">
		<div class="search">
			<input
				placeholder="搜索模版名称"
				bind:value={query}
				onkeydown={(e) => e.key === 'Enter' && doSearch()}
			/>
			<button class="search-btn" onclick={doSearch} aria-label="搜索" title="搜索">
				<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
					<circle cx="11" cy="11" r="7" /><line x1="16.5" y1="16.5" x2="21" y2="21" />
				</svg>
			</button>
		</div>
		{#if session.can('btn:batch_template:create')}
			<button class="primary" onclick={startCreate}>新增模版</button>
		{/if}
	</div>
</div>

<div class="list-wrap">
	<DataTable
		columns={COLUMNS}
		rows={paged}
		storageKey="batch_templates"
		indexOffset={(page - 1) * pageSize}
		emptyText="暂无模版"
		renderCell={cell}
	/>
</div>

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

{#if showForm}
	<div class="overlay" onclick={closeForm} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal xwide" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>{editId ? '编辑模版' : '新增模版'}</h2>
			{#if detailLoading}<p class="muted">加载中…</p>{/if}
			{#if detailFailed}<p class="warn">模版详情加载失败：保存时不会改动属性（避免误清空），请关闭后重试。</p>{/if}
			<form onsubmit={(e) => { e.preventDefault(); save(); }}>
				<div class="row2">
					<label>名称 *<input bind:value={form.name} autocomplete="off" /></label>
					<label>备注<input bind:value={form.remark} autocomplete="off" /></label>
				</div>
				<div class="attr-head">
					<span class="cb-title">属性清单</span>
					<button type="button" onclick={addAttr}>添加属性</button>
				</div>
				<div class="attr-list">
					<div class="attr-grid attr-head-row">
						<span>属性名</span>
						<span>属性值类型</span>
						<span class="center">是否必填</span>
						<span>默认值</span>
						<span class="center ops-col">操作</span>
					</div>
					{#each attrs as a, i (a.uid)}
						<div class="attr-row">
							<div class="attr-grid">
								<input class="attr-name" placeholder="属性名 *" bind:value={a.name} autocomplete="off" />
								<Combobox items={ATTR_TYPES} bind:value={a.attr_type} onchange={() => onTypeChange(a)} placeholder="选择类型" />
								<label class="req center"><input type="checkbox" bind:checked={a.is_required} /></label>
								{#if a.attr_type === 'enum'}
									<Combobox
										items={a.options.map((o) => ({ value: o, label: o }))}
										bind:value={a.default_value}
										placeholder={a.options.length ? '（默认值）' : '暂无候选值'}
									/>
								{:else if a.attr_type === 'image' || a.attr_type === 'video'}
									<input disabled placeholder="该类型不支持默认值" />
								{:else}
									<input placeholder="默认值" bind:value={a.default_value} autocomplete="off" />
								{/if}
								<span class="attr-ops center ops-col">
									<button type="button" disabled={i === 0} onclick={() => moveAttr(i, -1)} title="上移">↑</button>
									<button type="button" disabled={i === attrs.length - 1} onclick={() => moveAttr(i, 1)} title="下移">↓</button>
									<button type="button" class="danger" onclick={() => removeAttr(i)}>删除</button>
								</span>
							</div>
							{#if a.attr_type === 'enum'}
								<div class="opt-panel">
									<div class="opt-head">
										<span class="opt-label">候选值</span>
										<span class="opt-count">{a.options.length} 个</span>
									</div>
									{#if a.options.length}
										<div class="opt-chips">
											{#each a.options as o, j (o)}
												<span class="chip">
													<span class="chip-text">{o}</span>
													<span class="chip-ops">
														<button type="button" disabled={j === 0} onclick={() => moveOption(a, j, -1)} title="上移">‹</button>
														<button type="button" disabled={j === a.options.length - 1} onclick={() => moveOption(a, j, 1)} title="下移">›</button>
														<button type="button" class="chip-del" onclick={() => removeOption(a, j)} title="移除">×</button>
													</span>
												</span>
											{/each}
										</div>
									{:else}
										<p class="opt-empty muted">还没有候选值，请在下方输入并添加（枚举属性至少需要 1 个）。</p>
									{/if}
									<div class="opt-add">
										<input
											placeholder="输入候选值，回车添加"
											bind:value={a.optionInput}
											autocomplete="off"
											onkeydown={(e) => {
												if (e.key === 'Enter') {
													e.preventDefault();
													addOption(a);
												}
											}}
										/>
										<button type="button" onclick={() => addOption(a)}>＋ 添加</button>
									</div>
								</div>
							{/if}
						</div>
					{:else}
						<p class="muted empty-tip">暂无属性，点击「添加属性」定义第一个字段。</p>
					{/each}
				</div>
				<div class="actions">
					<button type="button" onclick={closeForm}>取消</button>
					<button type="submit" class="primary" disabled={saving || detailLoading}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showPicker}
	<ProductPickerModal
		bind:open={showPicker}
		title={`绑定商品 - ${bindTpl.name}`}
		selected={pickerInit.selected}
		selectedInfo={pickerInit.selectedInfo}
		disabledIds={pickerInit.disabledIds}
		confirmText="保存绑定"
		onconfirm={saveBind}
	/>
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
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #c0392b; }
	.warn { color: #b45309; background: #fffbeb; border: 1px solid #fde68a; border-radius: 4px; padding: 0.4rem 0.7rem; font-size: 0.85rem; margin: -0.4rem 0 0.8rem; }
	.tag { padding: 0.1rem 0.5rem; border-radius: 3px; background: #f0f0f0; font-size: 0.8rem; }
	.pager { display: flex; align-items: center; gap: 0.8rem; margin-top: 0.8rem; font-size: 0.85rem; color: #666; }
	/* 列表区域按视口高度动态固定，表格内部滚动（表头吸顶），分页条固定在列表下方 */
	.list-wrap { height: calc(100vh - 260px); min-height: 300px; display: flex; flex-direction: column; }
	.list-wrap :global(.table-card) { flex: 1; min-height: 0; display: flex; flex-direction: column; }
	.list-wrap :global(.table-scroll) { flex: 1; min-height: 0; overflow-y: auto; }
	.list-wrap :global(thead th) { position: sticky; top: 0; z-index: 2; background: #fff; }
	.pager select { padding: 0.3rem 0.5rem; border: 1px solid #d9d9d9; border-radius: 4px; }
	.pager button { padding: 0.3rem 0.7rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager button:disabled { opacity: 0.5; cursor: default; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: 360px; max-width: 92vw; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); position: relative; }
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	.modal.xwide { width: 860px; height: 640px; max-width: 94vw; max-height: 90vh; display: flex; flex-direction: column; }
	.modal.xwide h2 { flex-shrink: 0; }
	.modal.xwide form { flex: 1; display: flex; flex-direction: column; min-height: 0; }
	.modal.xwide .actions { flex-shrink: 0; }
	.modal .toast { position: absolute; top: 10px; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
	.row2 { display: flex; gap: 0.6rem; margin-bottom: 0.8rem; }
	.row2 label { flex: 1; display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; }
	.row2 input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.row2 input:focus { outline: none; border-color: #1677ff; }
	.cb-title { font-size: 0.85rem; color: #333; font-weight: 600; }
	.attr-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 0.5rem; flex-shrink: 0; }
	.attr-list { flex: 1; min-height: 0; overflow-y: auto; border: 1px solid #eee; border-radius: 6px; }
	/* 属性清单网格：表头行与数据行共用同一列宽定义，保证严格对齐 */
	.attr-grid { display: grid; grid-template-columns: minmax(140px, 1fr) 120px 72px minmax(150px, 1fr) 116px; gap: 0.5rem; align-items: center; padding: 0.45rem 0.6rem; }
	.attr-grid input, .attr-grid :global(.cb-input) { width: 100%; box-sizing: border-box; padding: 0.35rem 0.45rem; border: 1px solid #ccc; border-radius: 4px; font-size: 0.85rem; background: #fff; }
	.attr-grid input:focus, .attr-grid :global(.cb-input):focus { outline: none; border-color: #1677ff; }
	.attr-grid input:disabled { background: #f5f5f5; color: #aaa; }
	.attr-head-row { position: sticky; top: 0; z-index: 1; background: #fafafa; border-bottom: 1px solid #eee; font-size: 0.8rem; color: #666; font-weight: 600; }
	.center { text-align: center; justify-content: center; }
	.ops-col { display: flex; gap: 0.25rem; }
	.attr-row { border-bottom: 1px solid #f0f0f0; }
	.attr-row:last-child { border-bottom: none; }
	.attr-row:nth-child(odd) { background: #fcfcfc; }
	.req { display: flex; align-items: center; gap: 0.25rem; font-size: 0.8rem; color: #666; white-space: nowrap; }
	.attr-ops { display: flex; gap: 0.25rem; }
	.attr-ops button { padding: 0.2rem 0.5rem; font-size: 0.8rem; }
	.empty-tip { padding: 0.8rem 0.6rem; margin: 0; }
	/* 枚举候选值面板：与属性行同缩进的内嵌卡片 */
	.opt-panel { margin: 0.1rem 0.6rem 0.55rem; padding: 0.5rem 0.6rem 0.6rem; background: #f8fafd; border: 1px solid #e8eef7; border-radius: 6px; }
	.opt-head { display: flex; align-items: baseline; gap: 0.5rem; margin-bottom: 0.45rem; }
	.opt-label { font-size: 0.8rem; font-weight: 600; color: #555; }
	.opt-count { font-size: 0.75rem; color: #999; }
	.opt-empty { margin: 0 0 0.5rem; font-size: 0.8rem; }
	.opt-chips { display: flex; flex-wrap: wrap; gap: 0.4rem; margin-bottom: 0.5rem; }
	.opt-chips:empty { display: none; }
	.chip { display: inline-flex; align-items: center; max-width: 100%; background: #fff; border: 1px solid #d6e4ff; border-radius: 14px; font-size: 0.8rem; color: #333; overflow: hidden; }
	.chip-text { padding: 0.15rem 0.1rem 0.15rem 0.65rem; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	.chip-ops { display: inline-flex; align-items: center; flex-shrink: 0; border-left: 1px solid #eef2f8; margin-left: 0.3rem; }
	.chip-ops button { border: none; background: none; padding: 0.15rem 0.35rem; cursor: pointer; color: #999; font-size: 0.85rem; line-height: 1; }
	.chip-ops button:hover { color: #1677ff; background: #f0f7ff; }
	.chip-ops button:disabled { opacity: 0.35; cursor: default; }
	.chip-ops button:disabled:hover { color: #999; background: none; }
	.chip-del:hover { color: #c0392b !important; background: #fdf0ee !important; }
	.opt-add { display: flex; gap: 0.4rem; align-items: center; }
	.opt-add input { flex: 1; min-width: 0; max-width: 260px; padding: 0.35rem 0.5rem; border: 1px solid #ccc; border-radius: 4px; font-size: 0.8rem; background: #fff; }
	.opt-add input:focus { outline: none; border-color: #1677ff; }
	.opt-add button { padding: 0.35rem 0.7rem; font-size: 0.8rem; white-space: nowrap; }
</style>
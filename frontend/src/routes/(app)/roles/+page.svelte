<script>
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
	import DataTable from '$lib/DataTable.svelte';
	import PermConfig from '$lib/PermConfig.svelte';

	let roles = $state([]);
	let perms = $state([]);
	let query = $state('');
	let applied = $state('');
	let error = $state('');
	let toast = $state('');
	let toastTimer = null;
	let saving = $state(false);

	let showRole = $state(false);
	let roleEditId = $state(0);
	let roleForm = $state({ code: '', name: '', remark: '' });
	let states = $state({});
	let statesLoaded = $state(false);

	let showPerm = $state(false);
	let permRoleId = $state(0);
	let permRoleName = $state('');
	let permAdmin = $state(false);

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	async function load() {
		try {
			[roles, perms] = await Promise.all([api('/api/roles'), api('/api/permissions')]);
			error = '';
		} catch (e) {
			// 401 由 api.js 统一跳转登录页。
			// 403 不能回跳首页：守卫会把无首页权限的用户弹回本页，形成无限重定向；
			// 改为页内提示
			error = e.status === 403 ? '没有查看角色/权限的权限，请联系管理员开通' : e.message;
		}
	}

	const PAGE_SIZES = [100, 300, 500, 800];
	let page = $state(1);
	let pageSize = $state(100);

	const filteredRoles = $derived(
		roles.filter((r) => {
			const q = applied.trim();
			if (!q) return true;
			return r.code.includes(q) || (r.name || '').includes(q);
		})
	);
	const totalPages = $derived(Math.max(1, Math.ceil(filteredRoles.length / pageSize)));
	const paged = $derived(filteredRoles.slice((page - 1) * pageSize, page * pageSize));

	// 删除角色后列表变短时钳制页码，防止停在越界页显示空白
	$effect(() => {
		if (page > totalPages) page = totalPages;
	});

	function doSearch() {
		applied = query;
		page = 1;
	}

	function startCreateRole() {
		roleEditId = 0;
		roleForm = { code: '', name: '', remark: '' };
		states = {};
		statesLoaded = true;
		showRole = true;
	}

	// 请求序号：快速连点多个角色的"配置权限"时，丢弃过期响应，
	// 避免 states 与 roleForm 错位保存
	let editReqSeq = 0;
	async function startEditRole(r) {
		const seq = ++editReqSeq;
		roleEditId = r.id;
		roleForm = { code: r.code, name: r.name, remark: r.remark || '' };
		states = {};
		statesLoaded = false;
		try {
			const loaded = await api(`/api/roles/${r.id}/permissions`);
			if (seq !== editReqSeq) return;
			states = loaded;
			statesLoaded = true;
		} catch {
			// 拉取失败：保持未加载标记，保存时不提交权限部分，避免清空该角色现有权限
		}
		if (seq !== editReqSeq) return;
		showRole = true;
	}

	function closeRole() {
		showRole = false;
		toast = '';
	}

	function closePerm() {
		showPerm = false;
		toast = '';
	}

	async function saveRole() {
		// 按钮 disabled 不阻断回车触发的隐式提交，守卫防重复请求
		if (saving) return;
		if (!roleForm.code.trim()) {
			showToast('角色编码不能为空');
			return;
		}
		if (!roleForm.name.trim()) {
			showToast('角色名称不能为空');
			return;
		}
		saving = true;
		const wasEdit = !!roleEditId;
		try {
			if (roleEditId) {
				await api(`/api/roles/${roleEditId}`, {
					method: 'PUT',
					body: JSON.stringify({ code: roleForm.code, name: roleForm.name, remark: roleForm.remark })
				});
				showToast('角色已更新');
			} else {
				const created = await api('/api/roles', {
					method: 'POST',
					body: JSON.stringify({ code: roleForm.code.trim(), name: roleForm.name.trim(), remark: roleForm.remark })
				});
				roleEditId = created.id;
				showToast('角色已创建');
			}
			if (roleForm.code !== 'admin') {
				if (!statesLoaded) {
					showToast('权限配置加载失败，本次仅保存基本信息（权限未改动）');
				} else if (wasEdit && Object.keys(states).length === 0) {
					// 编辑已有角色且未配置任何权限：跳过权限提交，避免误清空
				} else {
					await api(`/api/roles/${roleEditId}/permissions`, {
						method: 'PUT',
						body: JSON.stringify({ states })
					});
				}
			}
			showRole = false;
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	let roleDeleting = false;
	async function deleteRole(r) {
		// 在途守卫：请求期间双击会让第二个 DELETE 返回 404，假错误提示覆盖成功提示
		if (roleDeleting) return;
		roleDeleting = true;
		try {
			await api(`/api/roles/${r.id}`, { method: 'DELETE' });
			showToast('角色已删除');
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			roleDeleting = false;
		}
	}

	// 请求序号：与 startEditRole 同理，防止快速切换角色时 states 错位
	let permReqSeq = 0;
	async function openPerms(r) {
		const seq = ++permReqSeq;
		permRoleId = r.id;
		permRoleName = r.name;
		if (r.code === 'admin') {
			permAdmin = true;
			states = Object.fromEntries(perms.map((x) => [x.code, 'allow']));
			showPerm = true;
			return;
		}
		permAdmin = false;
		try {
			const loaded = await api(`/api/roles/${r.id}/permissions`);
			if (seq !== permReqSeq) return;
			states = loaded;
			showPerm = true;
		} catch (e) {
			if (seq !== permReqSeq) return;
			showToast(e.message);
		}
	}

	async function savePerms() {
		saving = true;
		try {
			await api(`/api/roles/${permRoleId}/permissions`, {
				method: 'PUT',
				body: JSON.stringify({ states })
			});
			showToast('权限已保存');
			showPerm = false;
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	const COLUMNS = [
		{ key: 'code', label: '编码' },
		{ key: 'name', label: '名称' },
		{ key: 'remark', label: '备注' },
		{ key: 'is_system', label: '类型' },
		{ key: 'created_by', label: '建立人' },
		{ key: 'created_at', label: '建立时间' },
		{ key: 'updated_by', label: '修改人' },
		{ key: 'updated_at', label: '最后修改时间' },
		{ key: 'ops', label: '操作', fixedLast: true }
	];

	load();
</script>

{#snippet cell({ row, col })}
	{#if col.key === 'code'}{row.code}
	{:else if col.key === 'name'}{row.name}
	{:else if col.key === 'remark'}{row.remark || '-'}
	{:else if col.key === 'is_system'}
		{#if row.is_system}<span class="tag system">系统内置</span>{:else}<span class="tag">手动建立</span>{/if}
	{:else if col.key === 'created_by'}{row.created_by || '-'}
	{:else if col.key === 'created_at'}{row.created_at || '-'}
	{:else if col.key === 'updated_by'}{row.updated_by || '-'}
	{:else if col.key === 'updated_at'}{row.updated_at || '-'}
	{:else if col.key === 'ops'}
		{#if row.is_system}
			{#if session.can('btn:permission:update')}
				<button onclick={() => openPerms(row)}>配置权限</button>
			{/if}
		{:else}
			{#if session.can('btn:permission:update')}
				<button onclick={() => startEditRole(row)}>配置权限</button>
			{/if}
			{#if session.can('btn:permission:delete')}
				<button class="danger" onclick={() => deleteRole(row)}>删除</button>
			{/if}
		{/if}
	{/if}
{/snippet}

<div class="page-head">
	<h1>角色管理</h1>

	{#if error}<p class="error">{error}</p>{/if}
	{#if toast && !showRole && !showPerm}<div class="toast" role="alert">{toast}</div>{/if}

	<div class="toolbar">
		<div class="search">
			<input
				placeholder="搜索编码 / 名称"
				bind:value={query}
				onkeydown={(e) => e.key === 'Enter' && doSearch()}
			/>
			<button class="search-btn" onclick={doSearch} aria-label="搜索" title="搜索">
				<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
					<circle cx="11" cy="11" r="7" /><line x1="16.5" y1="16.5" x2="21" y2="21" />
				</svg>
			</button>
		</div>
		{#if session.can('btn:permission:create')}
			<button class="primary" onclick={startCreateRole}>新增角色</button>
		{/if}
	</div>
</div>

<div class="list-wrap">
	<DataTable
		columns={COLUMNS}
		rows={paged}
		storageKey="roles"
		colsPerm="btn:permission:cols"
		indexOffset={(page - 1) * pageSize}
		emptyText="暂无角色"
		renderCell={cell}
	/>
</div>

<div class="pager">
	<label class="per-page">每页显示
		<select bind:value={pageSize} onchange={() => (page = 1)}>
			{#each PAGE_SIZES as s (s)}<option value={s}>{s}</option>{/each}
		</select>
	</label>
	<span>共 {filteredRoles.length} 条</span>
	<button disabled={page <= 1} onclick={() => page--}>上一页</button>
	<span>第 {page} / {totalPages} 页</span>
	<button disabled={page >= totalPages} onclick={() => page++}>下一页</button>
</div>

{#if showRole}
	<div class="overlay" onclick={closeRole} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal xwide" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>{roleEditId ? '配置权限' : '新增角色'}</h2>
			{#if roleEditId && !statesLoaded}<p class="warn">权限配置加载失败：保存时不会改动该角色的权限。请关闭后重试，或检查网络后重新打开。</p>{/if}
			<form onsubmit={(e) => { e.preventDefault(); saveRole(); }}>
				<div class="row3">
					<label>编码 *<input bind:value={roleForm.code} disabled={!!roleEditId} autocomplete="off" /></label>
					<label>名称 *<input bind:value={roleForm.name} autocomplete="off" /></label>
					<label>备注<input bind:value={roleForm.remark} autocomplete="off" /></label>
				</div>
				<PermConfig perms={perms} bind:states />
				<div class="actions">
					<button type="button" onclick={closeRole}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showPerm}
	<div class="overlay" onclick={closePerm} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal xwide" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>配置权限 - {permRoleName}</h2>
			{#if permAdmin}<p class="muted" style="margin: -0.4rem 0 0.8rem;">超级管理员默认拥有全部权限，不可配置</p>{/if}
			<PermConfig perms={perms} bind:states disabled={permAdmin} />
			<div class="actions">
				<button type="button" onclick={closePerm}>取消</button>
				{#if !permAdmin}
					<button type="button" class="primary" disabled={saving} onclick={savePerms}>{saving ? '保存中…' : '保存'}</button>
				{/if}
			</div>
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
	.tag { padding: 0.1rem 0.5rem; border-radius: 3px; background: #f0f0f0; font-size: 0.8rem; margin-right: 0.3rem; }
	.tag.system { background: #e6f4ff; color: #1677ff; }
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #c0392b; }
	.warn { color: #b45309; background: #fffbeb; border: 1px solid #fde68a; border-radius: 4px; padding: 0.4rem 0.7rem; font-size: 0.85rem; margin: -0.4rem 0 0.8rem; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: 360px; max-width: 92vw; max-height: 80vh; overflow-y: auto; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.modal.wide { width: 480px; }
	.modal.xwide { width: 760px; height: 600px; max-width: 92vw; max-height: 88vh; display: flex; flex-direction: column; }
	.modal.xwide h2 { flex-shrink: 0; }
	.modal.xwide form { flex: 1; display: flex; flex-direction: column; min-height: 0; }
	.modal.xwide .actions { flex-shrink: 0; }
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.modal input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.modal input:focus { outline: none; border-color: #1677ff; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	.row3 { display: flex; gap: 0.6rem; }
	.row3 label { flex: 1; margin-bottom: 0.8rem; }
	.pager { display: flex; align-items: center; gap: 0.8rem; margin-top: 0.8rem; font-size: 0.85rem; color: #666; }
	/* 列表区域按视口高度动态固定，表格内部滚动（表头吸顶），分页条固定在列表下方 */
	.list-wrap { height: calc(100vh - 260px); min-height: 300px; display: flex; flex-direction: column; }
	.list-wrap :global(.table-card) { flex: 1; min-height: 0; display: flex; flex-direction: column; }
	.list-wrap :global(.table-scroll) { flex: 1; min-height: 0; overflow-y: auto; }
	.list-wrap :global(thead th) { position: sticky; top: 0; z-index: 2; background: #fff; }
	.pager select { padding: 0.3rem 0.5rem; border: 1px solid #ccc; border-radius: 4px; }
	.pager button { padding: 0.3rem 0.7rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager button:disabled { opacity: 0.5; cursor: default; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
	.modal { position: relative; }
	.modal .toast { position: absolute; top: 10px; }
</style>
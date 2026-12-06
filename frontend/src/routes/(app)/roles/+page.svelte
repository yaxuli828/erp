<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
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
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else if (e.status === 403) await goto('/');
			else error = e.message;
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

	function doSearch() {
		applied = query;
		page = 1;
	}

	function startCreateRole() {
		roleEditId = 0;
		roleForm = { code: '', name: '', remark: '' };
		showRole = true;
	}

	async function startEditRole(r) {
		roleEditId = r.id;
		roleForm = { code: r.code, name: r.name, remark: r.remark || '' };
		try {
			states = await api(`/api/roles/${r.id}/permissions`);
		} catch {
			states = {};
		}
		showRole = true;
	}

	async function saveRole() {
		saving = true;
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
				await api(`/api/roles/${roleEditId}/permissions`, {
					method: 'PUT',
					body: JSON.stringify({ states })
				});
			}
			showRole = false;
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	async function deleteRole(r) {
		try {
			await api(`/api/roles/${r.id}`, { method: 'DELETE' });
			showToast('角色已删除');
			await load();
		} catch (e) {
			showToast(e.message);
		}
	}

	async function openPerms(r) {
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
			states = await api(`/api/roles/${r.id}/permissions`);
			showPerm = true;
		} catch (e) {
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

	load();
</script>

<h1>角色管理</h1>

{#if error}<p class="error">{error}</p>{/if}
{#if toast}<div class="toast" role="alert">{toast}</div>{/if}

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

<div class="table-card">
	<table>
		<thead>
			<tr>
				<th>序号</th><th>编码</th><th>名称</th><th>备注</th><th>类型</th>
				<th>建立人</th><th>建立时间</th><th>修改人</th><th>最后修改时间</th><th>操作</th>
			</tr>
		</thead>
		<tbody>
			{#each paged as r, i (r.id)}
				<tr>
					<td>{(page - 1) * pageSize + i + 1}</td>
					<td>{r.code}</td>
					<td>{r.name}</td>
					<td>{r.remark || '-'}</td>
					<td>
						{#if r.is_system}<span class="tag system">系统内置</span>{:else}<span class="tag">手动建立</span>{/if}
					</td>
					<td>{r.created_by || '-'}</td>
					<td>{r.created_at || '-'}</td>
					<td>{r.updated_by || '-'}</td>
					<td>{r.updated_at || '-'}</td>
					<td class="ops">
						{#if r.is_system}
							<button onclick={() => openPerms(r)}>配置权限</button>
						{:else}
							{#if session.can('btn:permission:update')}
								<button onclick={() => startEditRole(r)}>配置权限</button>
							{/if}
							{#if session.can('btn:permission:delete')}
								<button class="danger" onclick={() => deleteRole(r)}>删除</button>
							{/if}
						{/if}
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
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
	<div class="overlay" onclick={() => (showRole = false)}>
		<div class="modal xwide" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>{roleEditId ? '配置权限' : '新增角色'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveRole(); }}>
				<div class="row3">
					<label>编码 *<input bind:value={roleForm.code} disabled={!!roleEditId} autocomplete="off" required /></label>
					<label>名称 *<input bind:value={roleForm.name} autocomplete="off" required /></label>
					<label>备注<input bind:value={roleForm.remark} autocomplete="off" /></label>
				</div>
				<PermConfig perms={perms} bind:states />
				<div class="actions">
					<button type="button" onclick={() => (showRole = false)}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

{#if showPerm}
	<div class="overlay" onclick={() => (showPerm = false)}>
		<div class="modal xwide" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>配置权限 - {permRoleName}</h2>
			{#if permAdmin}<p class="muted" style="margin: -0.4rem 0 0.8rem;">超级管理员默认拥有全部权限，不可配置</p>{/if}
			<PermConfig perms={perms} bind:states disabled={permAdmin} />
			<div class="actions">
				<button type="button" onclick={() => (showPerm = false)}>取消</button>
				{#if !permAdmin}
					<button type="button" class="primary" disabled={saving} onclick={savePerms}>{saving ? '保存中…' : '保存'}</button>
				{/if}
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
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	button:disabled { opacity: 0.6; cursor: default; }
	.table-card { background: #fff; border-radius: 8px; box-shadow: 0 1px 4px rgb(0 0 0 / 0.06); overflow-x: auto; }
	table { border-collapse: separate; border-spacing: 0; width: 100%; }
	th { background: #f5f7fa; color: #666; font-size: 0.85rem; font-weight: 600; text-align: left; padding: 0.65rem 0.9rem; white-space: nowrap; }
	td { padding: 0.65rem 0.9rem; border-bottom: 1px solid #f0f0f0; font-size: 0.9rem; white-space: nowrap; }
	tbody tr:last-child td { border-bottom: none; }
	tbody tr:nth-child(even) td { background: #fafafa; }
	tbody tr:hover td { background: #f0f7ff; }
	.ops { white-space: nowrap; }
	.ops button { padding: 0.25rem 0.7rem; font-size: 0.85rem; background: #fff; border: 1px solid #d9d9d9; border-radius: 4px; color: #1677ff; cursor: pointer; }
	.ops button.danger { color: #c0392b; }
	.ops button:hover { border-color: currentColor; }
	.tag { padding: 0.1rem 0.5rem; border-radius: 3px; background: #f0f0f0; font-size: 0.8rem; margin-right: 0.3rem; }
	.tag.system { background: #e6f4ff; color: #1677ff; }
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #c0392b; }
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
	.pager select { padding: 0.3rem 0.5rem; border: 1px solid #ccc; border-radius: 4px; }
	.pager button { padding: 0.3rem 0.7rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager button:disabled { opacity: 0.5; cursor: default; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
</style>
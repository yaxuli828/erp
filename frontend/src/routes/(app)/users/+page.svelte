<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';

	let users = $state([]);
	let roles = $state([]);
	let perms = $state([]);
	let query = $state('');
	let applied = $state('');
	let error = $state('');
	let toast = $state('');
	let toastTimer = null;

	// 弹窗状态
	let showUser = $state(false);
	let userEditId = $state(0);
	let userForm = $state({ username: '', password: '', display_name: '', role_ids: [] });
	let showRole = $state(false);
	let roleEditId = $state(0);
	let roleForm = $state({ code: '', name: '', remark: '' });
	let showPerm = $state(false);
	let permRoleId = $state(0);
	let permRoleName = $state('');
	let selected = $state([]);

	let saving = $state(false);

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	async function load() {
		try {
			[users, roles, perms] = await Promise.all([
				api('/api/users'),
				api('/api/roles'),
				api('/api/permissions')
			]);
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else if (e.status === 403) await goto('/');
			else error = e.message;
		}
	}

	const filteredUsers = $derived(
		users.filter((u) => {
			const q = applied.trim();
			if (!q) return true;
			return u.username.includes(q) || (u.display_name || '').includes(q);
		})
	);

	// ---- 用户 ----
	function startCreateUser() {
		userEditId = 0;
		userForm = { username: '', password: '', display_name: '', role_ids: [] };
		showUser = true;
	}
	function startEditUser(u) {
		userEditId = u.id;
		const ids = roles.filter((r) => u.roles.includes(r.code)).map((r) => r.id);
		userForm = { username: u.username, password: '', display_name: u.display_name || '', role_ids: ids };
		showUser = true;
	}
	async function saveUser() {
		saving = true;
		try {
			if (userEditId) {
				const body = { display_name: userForm.display_name, role_ids: userForm.role_ids };
				if (userForm.password) body.password = userForm.password;
				await api(`/api/users/${userEditId}`, { method: 'PUT', body: JSON.stringify(body) });
				showToast('用户已更新');
			} else {
				await api('/api/users', {
					method: 'POST',
					body: JSON.stringify({
						username: userForm.username.trim(),
						password: userForm.password,
						display_name: userForm.display_name.trim(),
						role_ids: userForm.role_ids
					})
				});
				showToast('用户已创建');
			}
			showUser = false;
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}
	async function deleteUser(u) {
		try {
			await api(`/api/users/${u.id}`, { method: 'DELETE' });
			showToast('用户已删除');
			await load();
		} catch (e) {
			showToast(e.message);
		}
	}

	// ---- 角色 ----
	function startCreateRole() {
		roleEditId = 0;
		roleForm = { code: '', name: '', remark: '' };
		showRole = true;
	}
	function startEditRole(r) {
		roleEditId = r.id;
		roleForm = { code: r.code, name: r.name, remark: r.remark || '' };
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
				await api('/api/roles', {
					method: 'POST',
					body: JSON.stringify({ code: roleForm.code.trim(), name: roleForm.name.trim(), remark: roleForm.remark })
				});
				showToast('角色已创建');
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

	// ---- 权限配置 ----
	async function openPerms(r) {
		permRoleId = r.id;
		permRoleName = r.name;
		try {
			selected = await api(`/api/roles/${r.id}/permissions`);
			showPerm = true;
		} catch (e) {
			showToast(e.message);
		}
	}
	function togglePerm(code) {
		selected = selected.includes(code)
			? selected.filter((c) => c !== code)
			: [...selected, code];
	}
	async function savePerms() {
		saving = true;
		try {
			await api(`/api/roles/${permRoleId}/permissions`, {
				method: 'PUT',
				body: JSON.stringify({ codes: selected })
			});
			showToast('权限已保存');
			showPerm = false;
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	// 权限目录分组
	const menuPerms = $derived(perms.filter((p) => p.type === 'menu'));
	const btnPerms = $derived(perms.filter((p) => p.type === 'button'));
	const dataPerms = $derived(perms.filter((p) => p.type === 'data'));
	const menuParents = $derived(menuPerms.filter((p) => !p.parent_code));

	load();
</script>

<h1>权限管理</h1>

{#if error}<p class="error">{error}</p>{/if}
{#if toast}<div class="toast" role="alert">{toast}</div>{/if}

<!-- 用户 -->
<div class="toolbar">
	<div class="search">
		<input placeholder="搜索用户名 / 显示名" bind:value={query} onkeydown={(e) => e.key === 'Enter' && (applied = query)} />
		<button class="search-btn" onclick={() => (applied = query)} aria-label="搜索" title="搜索">
			<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
				<circle cx="11" cy="11" r="7" /><line x1="16.5" y1="16.5" x2="21" y2="21" />
			</svg>
		</button>
	</div>
	{#if session.can('btn:permission:create')}
		<button class="primary" onclick={startCreateUser}>新增用户</button>
	{/if}
</div>

<div class="table-card">
	<table>
		<thead>
			<tr><th>序号</th><th>用户名</th><th>显示名</th><th>角色</th><th>操作</th></tr>
		</thead>
		<tbody>
			{#each filteredUsers as u, i (u.id)}
				<tr>
					<td>{i + 1}</td>
					<td>{u.username}</td>
					<td>{u.display_name || '-'}</td>
					<td>
						{#each u.roles as rc (rc)}
							<span class="tag">{rc}</span>
						{:else}
							<span class="muted">-</span>
						{/each}
					</td>
					<td class="ops">
						{#if session.can('btn:permission:update')}
							<button onclick={() => startEditUser(u)}>编辑</button>
						{/if}
						{#if session.can('btn:permission:delete')}
							<button class="danger" onclick={() => deleteUser(u)}>删除</button>
						{/if}
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
</div>

<!-- 角色 -->
<div class="toolbar" style="margin-top: 1.5rem;">
	<span></span>
	{#if session.can('btn:permission:create')}
		<button class="primary" onclick={startCreateRole}>新增角色</button>
	{/if}
</div>

<div class="table-card">
	<table>
		<thead>
			<tr><th>序号</th><th>编码</th><th>名称</th><th>备注</th><th>类型</th><th>操作</th></tr>
		</thead>
		<tbody>
			{#each roles as r, i (r.id)}
				<tr>
					<td>{i + 1}</td>
					<td>{r.code}</td>
					<td>{r.name}</td>
					<td>{r.remark || '-'}</td>
					<td>
						{#if r.is_system}<span class="tag system">系统内置</span>{:else}<span class="tag">自定义</span>{/if}
					</td>
					<td class="ops">
						{#if session.can('menu:permission')}
							<button onclick={() => openPerms(r)}>配置权限</button>
						{/if}
						{#if session.can('btn:permission:update') && !r.is_system}
							<button onclick={() => startEditRole(r)}>编辑</button>
						{/if}
						{#if session.can('btn:permission:delete') && !r.is_system}
							<button class="danger" onclick={() => deleteRole(r)}>删除</button>
						{/if}
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
</div>

<!-- 用户弹窗 -->
{#if showUser}
	<div class="overlay" onclick={() => (showUser = false)}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>{userEditId ? '编辑用户' : '新增用户'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveUser(); }}>
				<label>用户名 *<input bind:value={userForm.username} disabled={!!userEditId} required /></label>
				<label>{userEditId ? '新密码（留空不修改）' : '密码（至少 6 位）'}<input bind:value={userForm.password} type="password" required={!userEditId} /></label>
				<label>显示名<input bind:value={userForm.display_name} /></label>
				<div class="cb-group">
					<span class="cb-title">角色</span>
					{#each roles as r (r.id)}
						<label class="cb">
							<input type="checkbox" checked={userForm.role_ids.includes(r.id)}
								onchange={() => {
									userForm.role_ids = userForm.role_ids.includes(r.id)
										? userForm.role_ids.filter((x) => x !== r.id)
										: [...userForm.role_ids, r.id];
								}} />
							{r.name}
						</label>
					{/each}
				</div>
				<div class="actions">
					<button type="button" onclick={() => (showUser = false)}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

<!-- 角色弹窗 -->
{#if showRole}
	<div class="overlay" onclick={() => (showRole = false)}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>{roleEditId ? '编辑角色' : '新增角色'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveRole(); }}>
				<label>编码 *<input bind:value={roleForm.code} disabled={!!roleEditId} required /></label>
				<label>名称 *<input bind:value={roleForm.name} required /></label>
				<label>备注<input bind:value={roleForm.remark} /></label>
				<div class="actions">
					<button type="button" onclick={() => (showRole = false)}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

<!-- 权限配置弹窗 -->
{#if showPerm}
	<div class="overlay" onclick={() => (showPerm = false)}>
		<div class="modal wide" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>配置权限 - {permRoleName}</h2>
			<div class="perm-group">
				<span class="cb-title">菜单权限</span>
				{#each menuParents as p (p.code)}
					<label class="cb">
						<input type="checkbox" checked={selected.includes(p.code)} onchange={() => togglePerm(p.code)} />
						{p.name}
					</label>
					{#each menuPerms.filter((c) => c.parent_code === p.code) as c (c.code)}
						<label class="cb indent">
							<input type="checkbox" checked={selected.includes(c.code)} onchange={() => togglePerm(c.code)} />
							{c.name}
						</label>
					{/each}
				{/each}
			</div>
			<div class="perm-group">
				<span class="cb-title">按钮权限</span>
				{#each btnPerms as p (p.code)}
					<label class="cb">
						<input type="checkbox" checked={selected.includes(p.code)} onchange={() => togglePerm(p.code)} />
						{p.name}（{p.code}）
					</label>
				{/each}
			</div>
			<div class="perm-group">
				<span class="cb-title">数据权限</span>
				{#each dataPerms as p (p.code)}
					<label class="cb">
						<input type="checkbox" checked={selected.includes(p.code)} onchange={() => togglePerm(p.code)} />
						{p.name}
					</label>
				{/each}
			</div>
			<div class="actions">
				<button type="button" onclick={() => (showPerm = false)}>取消</button>
				<button type="button" class="primary" disabled={saving} onclick={savePerms}>{saving ? '保存中…' : '保存'}</button>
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
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.modal input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.modal input:focus { outline: none; border-color: #1677ff; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	.cb-group, .perm-group { margin-bottom: 0.8rem; }
	.cb-title { display: block; font-size: 0.85rem; color: #333; font-weight: 600; margin-bottom: 0.4rem; }
	.cb { display: flex; flex-direction: row; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #333; margin-bottom: 0.3rem; cursor: pointer; }
	.cb.indent { margin-left: 1.2rem; }
	.cb input { padding: 0; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
</style>
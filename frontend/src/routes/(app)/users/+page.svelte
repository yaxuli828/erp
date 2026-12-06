<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';

	let users = $state([]);
	let roles = $state([]);
	let query = $state('');
	let applied = $state('');
	let error = $state('');
	let toast = $state('');
	let toastTimer = null;
	let saving = $state(false);

	let showUser = $state(false);
	let userEditId = $state(0);
	let userForm = $state({ username: '', password: '', display_name: '', role_ids: [] });

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	async function load() {
		try {
			[users, roles] = await Promise.all([api('/api/users'), api('/api/roles')]);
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

	const PAGE_SIZES = [100, 300, 500, 800];
	let page = $state(1);
	let pageSize = $state(100);
	const totalPages = $derived(Math.max(1, Math.ceil(filteredUsers.length / pageSize)));
	const paged = $derived(filteredUsers.slice((page - 1) * pageSize, page * pageSize));

	function doSearch() {
		applied = query;
		page = 1;
	}

	function startCreateUser() {
		userEditId = 0;
		userForm = { username: '', password: '', display_name: '', role_ids: [] };
		showUser = true;
	}

	function startEditUser(u) {
		userEditId = u.id;
		const ids = roles.filter((r) => u.roles.includes(r.code)).map((r) => r.id);
		userForm = {
			username: u.username,
			password: '',
			display_name: u.display_name || '',
			role_ids: ids
		};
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

	load();
</script>

<h1>用户管理</h1>

{#if error}<p class="error">{error}</p>{/if}
{#if toast}<div class="toast" role="alert">{toast}</div>{/if}

<div class="toolbar">
	<div class="search">
		<input
			placeholder="搜索用户名 / 显示名"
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
		<button class="primary" onclick={startCreateUser}>新增用户</button>
	{/if}
</div>

<div class="table-card">
	<table>
		<thead>
			<tr>
				<th>序号</th><th>用户名</th><th>显示名</th><th>角色</th>
				<th>建立人</th><th>建立时间</th><th>修改人</th><th>最后修改时间</th><th>操作</th>
			</tr>
		</thead>
		<tbody>
			{#each paged as u, i (u.id)}
				<tr>
					<td>{(page - 1) * pageSize + i + 1}</td>
					<td>{u.username}</td>
					<td>{u.display_name || '-'}</td>
					<td>
						{#each u.roles as rc (rc)}
							<span class="tag">{rc}</span>
						{:else}
							<span class="muted">-</span>
						{/each}
					</td>
					<td>{u.created_by || '-'}</td>
					<td>{u.created_at || '-'}</td>
					<td>{u.updated_by || '-'}</td>
					<td>{u.updated_at || '-'}</td>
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

<div class="pager">
	<label class="per-page">每页显示
		<select bind:value={pageSize} onchange={() => (page = 1)}>
			{#each PAGE_SIZES as s (s)}<option value={s}>{s}</option>{/each}
		</select>
	</label>
	<span>共 {filteredUsers.length} 条</span>
	<button disabled={page <= 1} onclick={() => page--}>上一页</button>
	<span>第 {page} / {totalPages} 页</span>
	<button disabled={page >= totalPages} onclick={() => page++}>下一页</button>
</div>

{#if showUser}
	<div class="overlay" onclick={() => (showUser = false)}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>{userEditId ? '编辑用户' : '新增用户'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveUser(); }}>
				<label>用户名 *<input bind:value={userForm.username} disabled={!!userEditId} autocomplete="off" required /></label>
				<label>{userEditId ? '新密码（留空不修改）' : '密码（至少 6 位）'}<input bind:value={userForm.password} type="password" autocomplete="new-password" required={!userEditId} /></label>
				<label>显示名<input bind:value={userForm.display_name} autocomplete="off" /></label>
				<div class="cb-group">
					<span class="cb-title">角色</span>
					<div class="cb-grid">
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
				</div>
				<div class="actions">
					<button type="button" onclick={() => (showUser = false)}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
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
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #c0392b; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: 360px; max-width: 92vw; max-height: 80vh; overflow-y: auto; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.modal h2 { font-size: 1rem; margin: 0 0 0.9rem; }
	.modal label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	.modal input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	.modal input:focus { outline: none; border-color: #1677ff; }
	.modal .actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	.cb-group { margin-bottom: 0.8rem; }
	.cb-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0.35rem 0.8rem; }
	.modal label.cb { flex-direction: row; align-items: center; gap: 0.4rem; margin-bottom: 0; }
	.cb-grid .cb { margin-bottom: 0; }
	.cb-title { display: block; font-size: 0.85rem; color: #333; font-weight: 600; margin-bottom: 0.4rem; }
	.cb { display: flex; flex-direction: row; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #333; margin-bottom: 0.3rem; cursor: pointer; }
	.cb input { padding: 0; }
	.pager { display: flex; align-items: center; gap: 0.8rem; margin-top: 0.8rem; font-size: 0.85rem; color: #666; }
	.pager select { padding: 0.3rem 0.5rem; border: 1px solid #ccc; border-radius: 4px; }
	.pager button { padding: 0.3rem 0.7rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager button:disabled { opacity: 0.5; cursor: default; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
</style>
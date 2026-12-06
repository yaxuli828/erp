<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
	import DataTable from '$lib/DataTable.svelte';
	import ImportModal from '$lib/ImportModal.svelte';

	let users = $state([]);
	let roles = $state([]);
	let query = $state('');
	let applied = $state('');
	let showImport = $state(false);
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

	function validateUsers(rows, existing) {
		const out = { items: [], errors: [], warnings: [], problems: [] };
		if (!rows || !rows.length) return out;
		const head = (rows[0] || []).map((c) => String(c).trim());
		let uIdx = head.findIndex((h) => h === '用户名');
		let pIdx = head.findIndex((h) => h === '密码');
		let dIdx = head.findIndex((h) => h === '显示名');
		let rIdx = head.findIndex((h) => h === '角色');
		let start = 0;
		if (uIdx < 0) uIdx = 0;
		else start = 1;
		if (pIdx < 0) pIdx = 1;
		if (dIdx < 0) dIdx = 2;
		if (rIdx < 0) rIdx = 3;

		const seen = new Set();
		for (let i = start; i < rows.length; i++) {
			const r = rows[i] || [];
			const username = String(r[uIdx] ?? '').trim();
			const password = String(r[pIdx] ?? '').trim();
			const display = String(r[dIdx] ?? '').trim();
			const role = String(r[rIdx] ?? '').trim();
			const cols = [username, password ? '******' : '', display, role];
			const hasAny = r.some((c) => String(c ?? '').trim() !== '');
			if (!username) {
				if (hasAny) {
					const msg = `第 ${i + 1} 行：用户名（必填）未填写`;
					out.errors.push(msg);
					out.problems.push({ rowNo: i + 1, cols, reason: msg });
				}
				continue;
			}
			if (password.length < 6) {
				const msg = `第 ${i + 1} 行：密码至少 6 位`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			if (seen.has(username)) {
				const msg = `第 ${i + 1} 行：用户名「${username}」在文件内重复`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			seen.add(username);
			if (existing.has(username)) {
				const msg = `第 ${i + 1} 行：用户名「${username}」已存在`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			out.items.push({ username, password, display_name: display, role });
		}
		return out;
	}

	async function submitUsers(items) {
		const r = await api('/api/users/import', {
			method: 'POST',
			body: JSON.stringify({ items })
		});
		await load();
		return r;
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

	function closeUser() {
		showUser = false;
		toast = '';
	}

	async function saveUser() {
		if (!userForm.username.trim()) {
			showToast('用户名不能为空');
			return;
		}
		if (!userEditId) {
			if (!userForm.password) {
				showToast('密码不能为空');
				return;
			}
			if (userForm.password.length < 6) {
				showToast('密码至少 6 位');
				return;
			}
		}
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

	const COLUMNS = [
		{ key: 'username', label: '用户名' },
		{ key: 'display_name', label: '显示名' },
		{ key: 'roles', label: '角色' },
		{ key: 'created_by', label: '建立人' },
		{ key: 'created_at', label: '建立时间' },
		{ key: 'updated_by', label: '修改人' },
		{ key: 'updated_at', label: '最后修改时间' },
		{ key: 'ops', label: '操作', fixedLast: true }
	];

	load();
</script>

{#snippet cell({ row, col })}
	{#if col.key === 'username'}{row.username}
	{:else if col.key === 'display_name'}{row.display_name || '-'}
	{:else if col.key === 'roles'}
		{#each row.roles as rc (rc)}<span class="tag">{rc}</span>{/each}
	{:else if col.key === 'created_by'}{row.created_by || '-'}
	{:else if col.key === 'created_at'}{row.created_at || '-'}
	{:else if col.key === 'updated_by'}{row.updated_by || '-'}
	{:else if col.key === 'updated_at'}{row.updated_at || '-'}
	{:else if col.key === 'ops'}
		{#if session.can('btn:permission:update')}
			<button onclick={() => startEditUser(row)}>编辑</button>
		{/if}
		{#if session.can('btn:permission:delete')}
			<button class="danger" onclick={() => deleteUser(row)}>删除</button>
		{/if}
	{/if}
{/snippet}

<h1>用户管理</h1>

{#if error}<p class="error">{error}</p>{/if}
{#if toast && !showUser}<div class="toast" role="alert">{toast}</div>{/if}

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
	<div class="btn-group">
		{#if session.can('btn:permission:import')}
			<button onclick={() => (showImport = true)}>用户导入</button>
		{/if}
		{#if session.can('btn:permission:create')}
			<button class="primary" onclick={startCreateUser}>新增用户</button>
		{/if}
	</div>
</div>

<DataTable
	columns={COLUMNS}
	rows={paged}
	storageKey="users"
	colsPerm="btn:permission:cols"
	indexOffset={(page - 1) * pageSize}
	emptyText="暂无用户"
	renderCell={cell}
/>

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

{#if showImport}
	<ImportModal
		title="用户导入"
		headers={['用户名', '密码', '显示名', '角色']}
		example={[['zhangsan', '123456', '张三', '']]}
		templateName="用户导入模板.xlsx"
		problemName="问题数据-用户导入.xlsx"
		existing={new Set(users.map((u) => u.username))}
		validate={validateUsers}
		submit={submitUsers}
		onclose={() => (showImport = false)}
	/>
{/if}

{#if showUser}
	<div class="overlay" onclick={closeUser}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>{userEditId ? '编辑用户' : '新增用户'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveUser(); }}>
				<label>用户名 *<input bind:value={userForm.username} disabled={!!userEditId} autocomplete="off" /></label>
				<label>{userEditId ? '新密码（留空不修改）' : '密码（至少 6 位）'}<input bind:value={userForm.password} type="password" autocomplete="new-password" /></label>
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
					<button type="button" onclick={closeUser}>取消</button>
					<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
				</div>
			</form>
		</div>
	</div>
{/if}

<style>
	h1 { font-size: 1.4rem; }
	.toolbar { display: flex; gap: 0.8rem; align-items: center; justify-content: space-between; margin-bottom: 1rem; }
	.btn-group { display: flex; gap: 0.5rem; }
	.search { position: relative; display: flex; align-items: center; }
	.search input { width: 260px; padding: 0.45rem 2.2rem 0.45rem 0.7rem; border: 1px solid #ccc; border-radius: 4px; }
	.search input:focus { outline: none; border-color: #1677ff; }
	.search-btn { position: absolute; right: 4px; top: 50%; transform: translateY(-50%); background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: flex; align-items: center; }
	.search-btn:hover { color: #1677ff; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	button:disabled { opacity: 0.6; cursor: default; }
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
	.modal { position: relative; }
	.modal .toast { position: absolute; top: 10px; }
</style>
<script>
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

	// 后端长度校验按 UTF-8 字节计（VARCHAR 字节上限、bcrypt 72 字节截断），
	// HTML maxlength 按字符计，中文会漏放——前端统一用字节口径预检
	const byteLen = (s) => new TextEncoder().encode(s).length;

	// 角色列表是否加载成功：失败（或尚未加载完成）时一律视为不可用。
	// 初始值必须为 false——load() 先 users 后 roles，若初始 true，
	// roles 响应慢的窗口期编辑保存会发送空 role_ids 误清用户已有角色
	let rolesOk = $state(false);
	// 用户是否手动改动过角色复选框：改动后不再自动重算 role_ids
	let rolesTouched = $state(false);

	// 弹窗打开早于 roles 就绪的残余竞态兜底：startEditUser 对空 roles 求值会得到
	// role_ids: []，roles 到达后若直接保存仍会发送空集误清用户已有角色。
	// 这里在编辑弹窗打开且 roles 就绪后，用该用户现有角色重算勾选；
	// 用户一旦手动勾选过（rolesTouched）则尊重其操作不再覆盖。
	$effect(() => {
		if (!showUser || !userEditId || !rolesOk || rolesTouched) return;
		const u = users.find((x) => x.id === userEditId);
		if (!u) return;
		userForm.role_ids = roles.filter((r) => u.roles.includes(r.code)).map((r) => r.id);
	});

	async function load() {
		// 用户与角色分开请求：账号可能仅有用户菜单权限（无 menu:permission:roles），
		// Promise.all 耦合会让角色接口 403 拖垮整页用户列表
		try {
			users = await api('/api/users');
			error = '';
		} catch (e) {
			// 401 由 api.js 统一跳转登录页。
			// 403 不能回跳首页：守卫会把无首页权限的用户弹回本页，形成无限重定向；改为页内提示
			error = e.status === 403 ? '没有查看用户列表的权限，请联系管理员开通' : e.message;
			return;
		}
		try {
			roles = await api('/api/roles');
			rolesOk = true;
		} catch (e) {
			roles = [];
			rolesOk = false;
			error = e.status === 403 ? '没有查看角色列表的权限（menu:permission:roles），角色分配不可用' : e.message;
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

	// 删除/导入后列表变短时钳制页码，防止停在越界页显示空白
	$effect(() => {
		if (page > totalPages) page = totalPages;
	});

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
			if (byteLen(password) < 6) {
				const msg = `第 ${i + 1} 行：密码至少 6 位`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			// 与后端同口径预检：用户名/显示名按字符（码点，对齐 Rust chars().count()），密码按字节（bcrypt 72 字节截断）
			if ([...username].length > 64 || [...display].length > 64 || byteLen(password) > 72) {
				const msg = `第 ${i + 1} 行：字段超长（用户名/显示名最多 64 位、密码最多 72 位）`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			// 文件内/库内重复均按大小写不敏感判定（对齐后端 to_lowercase 去重与 ci 唯一键），
			// 否则 "ABC"/"abc" 通过前端预检、提交后才被后端判失败
			const lkey = username.toLowerCase();
			if (seen.has(lkey)) {
				const msg = `第 ${i + 1} 行：用户名「${username}」在文件内重复`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			seen.add(lkey);
			if (existing.has(lkey)) {
				const msg = `第 ${i + 1} 行：用户名「${username}」已存在`;
				out.errors.push(msg);
				out.problems.push({ rowNo: i + 1, cols, reason: msg });
				continue;
			}
			out.items.push({ username, password, display_name: display, role });
		}
		return out;
	}

	async function submitUsers(items, opts = {}) {
		const r = await api('/api/users/import', {
			method: 'POST',
			body: JSON.stringify({ items }),
			...opts
		});
		await load();
		return r;
	}

	function startCreateUser() {
		userEditId = 0;
		rolesTouched = false;
		userForm = { username: '', password: '', display_name: '', role_ids: [] };
		showUser = true;
	}

	function startEditUser(u) {
		userEditId = u.id;
		rolesTouched = false;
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
		// 按钮 disabled 不阻断回车触发的隐式提交，守卫防重复请求
		if (saving) return;
		if (!userForm.username.trim()) {
			showToast('用户名不能为空');
			return;
		}
		// 与后端同口径预检：用户名/显示名按码点（对齐 Rust chars().count()），密码按字节
		if ([...userForm.username.trim()].length > 64) {
			showToast('用户名最长 64 位');
			return;
		}
		if ([...userForm.display_name.trim()].length > 64) {
			showToast('显示名最长 64 位');
			return;
		}
		if (!userEditId) {
			if (!userForm.password) {
				showToast('密码不能为空');
				return;
			}
			if (byteLen(userForm.password.trim()) < 6) {
				showToast('密码至少 6 位');
				return;
			}
			if (byteLen(userForm.password) > 72) {
				showToast('密码最长 72 位');
				return;
			}
		} else if (userForm.password) {
			// 编辑改密同样校验，避免提交后才被后端 400
			// （后端 update 走 check_password_len：trim 后 ≥6、原始 ≤72 字节）
			if (byteLen(userForm.password.trim()) < 6) {
				showToast('密码至少 6 位');
				return;
			}
			if (byteLen(userForm.password) > 72) {
				showToast('密码最长 72 位');
				return;
			}
		}
		saving = true;
		try {
			if (userEditId) {
				// 角色加载失败时不发送 role_ids：后端 Option 字段不传即不改，
				// 避免用空选择误清用户已有角色
				const body = { display_name: userForm.display_name };
				if (rolesOk) body.role_ids = userForm.role_ids;
				if (userForm.password) body.password = userForm.password;
				await api(`/api/users/${userEditId}`, { method: 'PUT', body: JSON.stringify(body) });
				showToast('用户已更新');
			} else {
				// 角色列表不可用时拦截新建：否则会静默创建无任何角色的用户
				if (!rolesOk) {
					showToast('角色列表不可用，无法为新用户分配角色；请先开通 menu:permission:roles 权限');
					return;
				}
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

	let userDeleting = false;
	async function deleteUser(u) {
		// 在途守卫：请求期间双击会让第二个 DELETE 返回 404，假错误提示覆盖成功提示
		if (userDeleting) return;
		userDeleting = true;
		try {
			await api(`/api/users/${u.id}`, { method: 'DELETE' });
			showToast('用户已删除');
			await load();
		} catch (e) {
			showToast(e.message);
		} finally {
			userDeleting = false;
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

<div class="page-head">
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
</div>

<div class="list-wrap">
	<DataTable
		columns={COLUMNS}
		rows={paged}
		storageKey="users"
		colsPerm="btn:permission:cols"
		indexOffset={(page - 1) * pageSize}
		emptyText="暂无用户"
		renderCell={cell}
	/>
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

{#if showImport}
	<ImportModal
		title="用户导入"
		headers={['用户名', '密码', '显示名', '角色']}
		example={[['zhangsan', '123456', '张三', '']]}
		templateName="用户导入模板.xlsx"
		problemName="问题数据-用户导入.xlsx"
		existing={new Set(users.map((u) => u.username.toLowerCase()))}
		validate={validateUsers}
		submit={submitUsers}
		onclose={() => (showImport = false)}
	/>
{/if}

{#if showUser}
	<div class="overlay" onclick={closeUser} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
			<h2>{userEditId ? '编辑用户' : '新增用户'}</h2>
			<form onsubmit={(e) => { e.preventDefault(); saveUser(); }}>
				<label>用户名 *<input bind:value={userForm.username} disabled={!!userEditId} autocomplete="off" /></label>
				<label>{userEditId ? '新密码（留空不修改）' : '密码（至少 6 位）'}<input bind:value={userForm.password} type="password" autocomplete="new-password" /></label>
				<label>显示名<input bind:value={userForm.display_name} autocomplete="off" /></label>
				<div class="cb-group">
					<span class="cb-title">角色</span>
					{#if !rolesOk}<p class="error">{userEditId ? '角色列表不可用，保存时不会改动该用户已有角色' : '角色列表不可用，无法新建用户；请联系管理员开通 menu:permission:roles'}</p>{/if}
					<div class="cb-grid">
					{#each roles as r (r.id)}
						<label class="cb">
							<input type="checkbox" checked={userForm.role_ids.includes(r.id)}
								onchange={() => {
									rolesTouched = true;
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
	h1 { font-size: 1.4rem; margin: 0 0 0.4rem; }
	.page-head { padding-top: 0.2rem; }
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
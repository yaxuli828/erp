<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';

	let me = $state(null);
	let users = $state([]);
	let error = $state('');
	let loading = $state(false);
	let form = $state({ username: '', password: '', display_name: '', role: 'operator' });

	async function load() {
		error = '';
		try {
			me = await api('/api/auth/me');
			if (me.role === 'admin') users = await api('/api/users');
		} catch (e) {
			if (e.status === 401) {
				await goto('/login');
				return;
			}
			error = e.message;
		}
	}

	async function create() {
		loading = true;
		error = '';
		try {
			await api('/api/users', {
				method: 'POST',
				body: JSON.stringify({
					username: form.username.trim(),
					password: form.password,
					display_name: form.display_name.trim(),
					role: form.role
				})
			});
			form = { username: '', password: '', display_name: '', role: 'operator' };
			await load();
		} catch (e) {
			error = e.message;
		} finally {
			loading = false;
		}
	}

	async function toggleRole(u) {
		error = '';
		try {
			await api(`/api/users/${u.id}`, {
				method: 'PUT',
				body: JSON.stringify({ role: u.role === 'admin' ? 'operator' : 'admin' })
			});
			await load();
		} catch (e) {
			error = e.message;
		}
	}

	load();
</script>

<h1>用户管理</h1>

{#if error}<p class="error">{error}</p>{/if}

{#if me && me.role !== 'admin'}
	<p class="muted">当前账号不是管理员，无法查看用户管理。</p>
{:else}
	<section>
		<h2>新建用户</h2>
		<form onsubmit={(e) => { e.preventDefault(); create(); }}>
			<input bind:value={form.username} placeholder="用户名" required />
			<input bind:value={form.password} type="password" placeholder="密码（至少 6 位）" required minlength="6" />
			<input bind:value={form.display_name} placeholder="显示名（可选）" />
			<select bind:value={form.role}>
				<option value="operator">操作员</option>
				<option value="admin">管理员</option>
			</select>
			<button disabled={loading}>创建</button>
		</form>
	</section>

	<section>
		<h2>用户列表</h2>
		{#if users.length}
			<table>
				<thead>
					<tr><th>ID</th><th>用户名</th><th>显示名</th><th>角色</th><th></th></tr>
				</thead>
				<tbody>
					{#each users as u (u.id)}
						<tr>
							<td>{u.id}</td>
							<td>{u.username}</td>
							<td>{u.display_name || '-'}</td>
							<td>{u.role === 'admin' ? '管理员' : '操作员'}</td>
							<td><button onclick={() => toggleRole(u)}>
								{u.role === 'admin' ? '降为操作员' : '升为管理员'}
							</button></td>
						</tr>
					{/each}
				</tbody>
			</table>
		{:else}
			<p class="muted">暂无用户</p>
		{/if}
	</section>
{/if}

<style>
	h1 { font-size: 1.4rem; }
	section { margin-bottom: 1.5rem; }
	form { display: flex; gap: 0.5rem; flex-wrap: wrap; }
	input, select { padding: 0.4rem; border: 1px solid #ccc; border-radius: 4px; }
	input:focus, select:focus { outline: none; border-color: #1677ff; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	table { border-collapse: collapse; width: 100%; }
	th, td { border-bottom: 1px solid #ddd; padding: 0.4rem 0.6rem; text-align: left; }
	.muted { color: #888; }
	.error { color: #c0392b; }
</style>
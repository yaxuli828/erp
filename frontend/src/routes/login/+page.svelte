<script>
	import { goto } from '$app/navigation';
	import { api, setToken } from '$lib/api';

	let username = $state('');
	let password = $state('');
	let error = $state('');
	let loading = $state(false);

	async function submit(e) {
		e.preventDefault();
		loading = true;
		error = '';
		try {
			const res = await api('/api/auth/login', {
				method: 'POST',
				body: JSON.stringify({ username, password })
			});
			setToken(res.token);
			await goto('/');
		} catch (e) {
			error = e.message;
		} finally {
			loading = false;
		}
	}
</script>

<div class="wrap">
	<form class="card" onsubmit={submit}>
		<h1>ERP 系统</h1>
		<p class="muted">请登录以进入后台</p>

		<label>
			用户名
			<input bind:value={username} autocomplete="username" required />
		</label>
		<label>
			密码
			<input bind:value={password} type="password" autocomplete="current-password" required />
		</label>

		{#if error}<p class="error">{error}</p>{/if}

		<button disabled={loading}>{loading ? '登录中…' : '登 录'}</button>
	</form>
</div>

<style>
	.wrap {
		min-height: 100vh;
		display: flex;
		align-items: center;
		justify-content: center;
		background: #f0f2f5;
		font-family: system-ui, sans-serif;
	}
	.card {
		background: #fff;
		padding: 2rem;
		border-radius: 8px;
		box-shadow: 0 2px 12px rgb(0 0 0 / 0.08);
		width: 320px;
		display: flex;
		flex-direction: column;
		gap: 0.8rem;
	}
	h1 { font-size: 1.4rem; margin: 0; }
	label { display: flex; flex-direction: column; gap: 0.3rem; font-size: 0.9rem; }
	input { padding: 0.5rem; border: 1px solid #ccc; border-radius: 4px; }
	button { padding: 0.6rem; border: none; border-radius: 4px; background: #1677ff; color: #fff; cursor: pointer; }
	button:disabled { background: #91caff; }
	.muted { color: #888; margin: 0; font-size: 0.85rem; }
	.error { color: #c0392b; margin: 0; font-size: 0.85rem; }
</style>
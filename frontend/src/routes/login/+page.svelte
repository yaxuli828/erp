<script>
	import { goto } from '$app/navigation';
	import { api, setToken } from '$lib/api';

	let username = $state('');
	let password = $state('');
	let error = $state('');
	let loading = $state(false);
	let invalid = $state(false);

	async function submit() {
		loading = true;
		error = '';
		invalid = false;
		try {
			const res = await api('/api/auth/login', {
				method: 'POST',
				body: JSON.stringify({ username, password })
			});
			setToken(res.token);
			await goto('/');
		} catch (e) {
			if (e.status === 401) {
				// 用户名或密码错误：输入框标红 + 卡片抖动，重新输入自动清除
				invalid = false;
				requestAnimationFrame(() => (invalid = true));
			} else {
				error = e.message;
			}
		} finally {
			loading = false;
		}
	}
</script>

<div class="wrap">
	<form class="card" class:shake={invalid} onsubmit={(e) => { e.preventDefault(); submit(); }}>
		<h1>ERP 系统</h1>

		<label>
			用户名
			<input bind:value={username} class:invalid autocomplete="username" required
				oninput={() => (invalid = false)} />
		</label>
		<label>
			密码
			<input bind:value={password} type="password" class:invalid autocomplete="current-password" required
				oninput={() => (invalid = false)} />
		</label>

		{#if error}<p class="error">{error}</p>{/if}

		<button type="button" disabled={loading} onclick={() => submit()}>{loading ? '登录中…' : '登 录'}</button>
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
	input { padding: 0.5rem; border: 1px solid #ccc; border-radius: 4px; transition: border-color 0.2s, box-shadow 0.2s, background 0.2s; }
	input.invalid { border-color: #e74c3c; box-shadow: 0 0 0 3px rgb(231 76 60 / 0.25); background: #fff5f5; }
	.card.shake { animation: shake 0.45s; }
	@keyframes shake {
		0%, 100% { transform: translateX(0); }
		20% { transform: translateX(-8px); }
		40% { transform: translateX(8px); }
		60% { transform: translateX(-5px); }
		80% { transform: translateX(5px); }
	}
	button { padding: 0.6rem; border: none; border-radius: 4px; background: #1677ff; color: #fff; cursor: pointer; }
	button:disabled { background: #91caff; }
	.error { color: #c0392b; margin: 0; font-size: 0.85rem; }
</style>
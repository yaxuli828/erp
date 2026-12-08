<script>
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { api, setToken } from '$lib/api';

	// 登录态
	let username = $state('');
	let password = $state('');
	// 初始注册态
	let needsInit = $state(false);
	let checking = $state(true);
	let regUsername = $state('');
	let regPassword = $state('');
	let regConfirm = $state('');

	let loading = $state(false);
	let toast = $state('');
	let toastTimer = null;

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	onMount(async () => {
		try {
			const r = await fetch('/api/auth/bootstrap').then((r) => r.json());
			needsInit = r.needs_init;
		} catch {
			needsInit = false;
		}
		checking = false;
	});

	async function submit() {
		// 按钮 disabled 不阻断输入框回车触发的隐式提交，须守卫防重复请求
		if (loading) return;
		loading = true;
		try {
			const res = await api('/api/auth/login', {
				method: 'POST',
				body: JSON.stringify({ username, password })
			});
			setToken(res.token);
			await goto('/');
		} catch (e) {
			showToast(e.status === 401 ? '用户名或密码错误' : e.message);
		} finally {
			loading = false;
		}
	}

	async function register() {
		// 同上：防回车隐式提交造成重复注册请求
		if (loading) return;
		if (regPassword !== regConfirm) {
			showToast('两次输入的密码不一致');
			return;
		}
		// 与后端 register 同口径：用户名按字符（utf8mb4 VARCHAR 按字符计），
		// 密码按字节（bcrypt 72 字节截断）；判空/下限顺序与后端一致
		const byteLen = (s) => new TextEncoder().encode(s).length;
		if (!regUsername.trim()) {
			showToast('用户名不能为空');
			return;
		}
		if ([...regUsername.trim()].length > 64) {
			showToast('用户名最长 64 位');
			return;
		}
		if (byteLen(regPassword.trim()) < 6) {
			showToast('密码至少 6 位');
			return;
		}
		if (byteLen(regPassword) > 72) {
			showToast('密码最长 72 位');
			return;
		}
		loading = true;
		try {
			const res = await api('/api/auth/register', {
				method: 'POST',
				body: JSON.stringify({
					username: regUsername.trim(),
					password: regPassword,
					display_name: '系统管理员'
				})
			});
			setToken(res.token);
			await goto('/');
		} catch (e) {
			showToast(e.message);
		} finally {
			loading = false;
		}
	}
</script>

<div class="wrap">
	<form
		class="card"
		autocomplete="off"
		onsubmit={(e) => {
			e.preventDefault();
			needsInit ? register() : submit();
		}}
	>
		<h1>后台登录</h1>

		{#if checking}
			<p class="muted">加载中…</p>
		{:else if needsInit}
			<p class="muted">系统尚未初始化，请创建首个管理员账号</p>
			<label>
				用户名
				<input bind:value={regUsername} autocomplete="off" required />
			</label>
			<label>
				密码（至少 6 位）
				<input bind:value={regPassword} type="password" autocomplete="new-password" required minlength="6" maxlength="72" />
			</label>
			<label>
				确认密码
				<input bind:value={regConfirm} type="password" autocomplete="new-password" required />
			</label>
			<button type="submit" disabled={loading}>
				{loading ? '创建中…' : '创建管理员并进入'}
			</button>
		{:else}
			<label>
				用户名
				<input bind:value={username} autocomplete="off" required />
			</label>
			<label>
				密码
				<input bind:value={password} type="password" autocomplete="new-password" required />
			</label>
			<button type="submit" disabled={loading}>
				{loading ? '登录中…' : '登 录'}
			</button>
		{/if}
	</form>
</div>

{#if toast}
	<div class="toast" role="alert">{toast}</div>
{/if}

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
	label { display: flex; flex-direction: column; gap: 0.3rem; font-size: 0.9rem; color: #999; }
	input { padding: 0.5rem; border: 1px solid #ccc; border-radius: 4px; }
	input:focus { outline: none; border-color: #1677ff; }
	button { padding: 0.6rem; border: none; border-radius: 4px; background: #1677ff; color: #fff; cursor: pointer; }
	button:disabled { background: #91caff; }
	.muted { color: #888; margin: 0; font-size: 0.85rem; }
	.toast {
		position: fixed;
		top: 24px;
		left: 50%;
		transform: translateX(-50%);
		background: rgb(0 0 0 / 0.75);
		color: #fff;
		padding: 0.5rem 1.2rem;
		border-radius: 4px;
		font-size: 0.9rem;
		z-index: 100;
	}
</style>
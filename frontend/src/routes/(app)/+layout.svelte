<script>
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, clearToken, getToken } from '$lib/api';

	let user = $state(null);
	let ready = $state(false);

	onMount(async () => {
		if (!getToken()) {
			await goto('/login');
			return;
		}
		try {
			user = await api('/api/auth/me');
			ready = true;
		} catch {
			await goto('/login');
		}
	});

	function logout() {
		clearToken();
		goto('/login');
	}
</script>

{#if ready}
	<nav>
		<span class="brand">ERP 系统</span>
		<a href="/" class:active={page.url.pathname === '/'}>仪表盘</a>
		<a href="/products/units" class:active={page.url.pathname === '/products/units'}>单位维护</a>
		{#if user.role === 'admin'}
			<a href="/users" class:active={page.url.pathname === '/users'}>用户管理</a>
		{/if}
		<span class="spacer"></span>
		<span class="who">{user.display_name || user.username}（{user.role === 'admin' ? '管理员' : '操作员'}）</span>
		<button onclick={logout}>退出</button>
	</nav>
	<main>
		<slot />
	</main>
{:else}
	<main class="loading">加载中…</main>
{/if}

<style>
	nav {
		display: flex;
		align-items: stretch;
		gap: 0.2rem;
		padding: 0 1.2rem;
		background: #001529;
		color: #fff;
		font-family: system-ui, sans-serif;
	}
	.brand { font-weight: 700; margin-right: 0.5rem; align-self: center; }
	nav a { color: #ffffffb3; text-decoration: none; padding: 0.8rem 0.8rem; border-radius: 0; display: flex; align-items: center; }
	nav a:hover, nav a.active { background: rgb(255 255 255 / 0.1); color: #fff; }
	.spacer { flex: 1; }
	.who { font-size: 0.85rem; color: #ffffffb3; align-self: center; }
	nav button { border: 1px solid #ffffff59; background: transparent; color: #fff; border-radius: 4px; padding: 0.25rem 0.7rem; cursor: pointer; align-self: center; }
	main { padding: 1.5rem; font-family: system-ui, sans-serif; }
	.loading { padding: 3rem; text-align: center; color: #888; }
</style>
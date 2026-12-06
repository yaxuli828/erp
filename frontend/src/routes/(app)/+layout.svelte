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
		<a href="/products" class:active={page.url.pathname === '/products'}>商品主数据</a>
		<a href="/dicts" class:active={page.url.pathname === '/dicts'}>数据字典</a>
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
		align-items: center;
		gap: 1rem;
		padding: 0.6rem 1.2rem;
		background: #001529;
		color: #fff;
		font-family: system-ui, sans-serif;
	}
	.brand { font-weight: 700; margin-right: 0.5rem; }
	nav a { color: #ffffffb3; text-decoration: none; padding: 0.3rem 0.6rem; border-radius: 4px; }
	nav a.active { background: #1677ff; color: #fff; }
	.spacer { flex: 1; }
	.who { font-size: 0.85rem; color: #ffffffb3; }
	nav button { border: 1px solid #ffffff59; background: transparent; color: #fff; border-radius: 4px; padding: 0.25rem 0.7rem; cursor: pointer; }
	main { max-width: 860px; margin: 1.5rem auto; padding: 0 1rem; font-family: system-ui, sans-serif; }
	.loading { padding: 3rem; text-align: center; color: #888; }
</style>
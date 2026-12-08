<script>
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { clearToken, getToken } from '$lib/api';
	import { session } from '$lib/session.svelte.js';

	let ready = $state(false);

	// 路由 → 所需菜单权限（与导航门控编码一致）
	const ROUTE_PERMS = [
		['/', 'menu:dashboard'],
		['/products/maintenance', 'menu:maintenance'],
		['/products/units', 'menu:units'],
		['/products/categories', 'menu:categories'],
		['/products/batch-templates', 'menu:batch_template'],
		['/users', 'menu:permission:users'],
		['/roles', 'menu:permission:roles']
	];

	async function refreshMe() {
		const me = await session.refreshMe();
		ready = true;
		return me;
	}

	onMount(async () => {
		if (!getToken()) {
			await goto('/login');
			return;
		}
		try {
			await refreshMe();
		} catch {
			await goto('/login');
		}
	});

	// 路由级权限守卫：ready 后按当前路径校验菜单权限；
	// 无权限时跳转到首个有权路由（而非一律回 '/'，避免无 dashboard 权限时原地死循环）；
	// 无任何有权路由时停留并显示无权限提示
	$effect(() => {
		const path = page.url.pathname;
		if (!ready || !session.user) return;
		const need = ROUTE_PERMS.find(([p]) => path === p);
		if (!need || session.can(need[1])) return;
		const fallback = ROUTE_PERMS.find(([, code]) => session.can(code));
		if (fallback && fallback[0] !== path) goto(fallback[0]);
	});

	function logout() {
		clearToken();
		session.clear();
		goto('/login');
	}

	// 当前路径无权且无任何可跳转的有权路由时，显示提示而非空白页
	const denied = $derived(
		ready &&
			session.user &&
			(() => {
				const need = ROUTE_PERMS.find(([p]) => page.url.pathname === p);
				if (!need || session.can(need[1])) return false;
				return !ROUTE_PERMS.some(([, code]) => session.can(code));
			})()
	);
</script>

{#if ready}
	<nav>
		<span class="brand">ERP 系统</span>
		{#if session.can('menu:dashboard')}
			<a href="/" class:active={page.url.pathname === '/'}>仪表盘</a>
		{/if}
		{#if session.can('menu:products') || session.can('menu:units') || session.can('menu:maintenance') || session.can('menu:batch_template')}
			<div class="menu" class:active={page.url.pathname.startsWith('/products')}>
				<span>商品主数据</span>
				<div class="dropdown">
					{#if session.can('menu:maintenance')}
						<a href="/products/maintenance" class:active={page.url.pathname === '/products/maintenance'}>商品维护</a>
					{/if}
					{#if session.can('menu:units')}
						<a href="/products/units" class:active={page.url.pathname === '/products/units'}>单位维护</a>
					{/if}
					{#if session.can('menu:categories')}
						<a href="/products/categories" class:active={page.url.pathname === '/products/categories'}>分类维护</a>
					{/if}
					{#if session.can('menu:batch_template')}
						<a href="/products/batch-templates" class:active={page.url.pathname === '/products/batch-templates'}>批次模版</a>
					{/if}
				</div>
			</div>
		{/if}
		{#if session.can('menu:permission') || session.can('menu:permission:users') || session.can('menu:permission:roles')}
			<div class="menu" class:active={page.url.pathname === '/users' || page.url.pathname === '/roles'}>
				<span>权限管理</span>
				<div class="dropdown">
					{#if session.can('menu:permission:users')}
						<a href="/users" class:active={page.url.pathname === '/users'}>用户管理</a>
					{/if}
					{#if session.can('menu:permission:roles')}
						<a href="/roles" class:active={page.url.pathname === '/roles'}>角色管理</a>
					{/if}
				</div>
			</div>
		{/if}
		<span class="spacer"></span>
		{#if session.user}
			<span class="who">{session.user.display_name || session.user.username}（{session.user.role === 'admin' ? '管理员' : '操作员'}）</span>
		{/if}
		<button onclick={logout}>退出</button>
	</nav>
	<main>
		{#if denied}
			<p class="denied">您没有访问当前页面的权限，请联系管理员分配。</p>
		{:else}
			<slot />
		{/if}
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
		/* 顶部主菜单固定（脱离文档流），高度由 main 的 padding-top 预留 */
		position: fixed;
		top: 0;
		left: 0;
		right: 0;
		z-index: 40;
	}
	.brand { font-weight: 700; margin-right: 0.5rem; align-self: center; }
	nav a { color: #ffffffb3; text-decoration: none; padding: 0.8rem 0.8rem; border-radius: 0; display: flex; align-items: center; }
	nav a:hover, nav a.active { background: rgb(255 255 255 / 0.1); color: #fff; }
	.menu { position: relative; display: flex; }
	.menu > span { color: #ffffffb3; padding: 0.8rem; display: flex; align-items: center; cursor: default; }
	.menu:hover > span, .menu.active > span { background: rgb(255 255 255 / 0.1); color: #fff; }
	.dropdown { display: none; position: absolute; top: 100%; left: 0; min-width: 110px; background: #002140; border-radius: 4px; box-shadow: 0 2px 8px rgb(0 0 0 / 0.3); padding: 0.3rem 0; z-index: 10; }
	.menu:hover .dropdown { display: block; }
	/* 透明桥接区：填充下拉与主菜单之间的间隙，保持悬停连续 */
	.menu::after { content: ''; position: absolute; top: 100%; left: 0; width: 100%; height: 2px; }
	.dropdown { top: calc(100% + 2px); }
	.dropdown a { display: block; padding: 0.4rem 0.9rem; }
	.dropdown a:hover, .dropdown a.active { background: rgb(255 255 255 / 0.1); color: #fff; }
	.spacer { flex: 1; }
	.who { font-size: 0.85rem; color: #ffffffb3; align-self: center; }
	nav button { border: 1px solid #ffffff59; background: transparent; color: #fff; border-radius: 4px; padding: 0.25rem 0.7rem; cursor: pointer; align-self: center; }
	main { padding: 1.5rem; font-family: system-ui, sans-serif; padding-top: calc(1.5rem + 48px); }
	.loading { padding: 3rem; text-align: center; color: #888; }
	.denied { padding: 2rem; text-align: center; color: #888; }
</style>
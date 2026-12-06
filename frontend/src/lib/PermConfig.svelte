<script>
	// 权限配置组件：菜单权限（一二级）+ 按二级菜单分组的按钮权限与数据权限（含列可见性）
	let { perms, selected = $bindable([]) } = $props();

	const menuPerms = $derived(perms.filter((p) => p.type === 'menu'));
	const menuParents = $derived(menuPerms.filter((p) => !p.parent_code));
	const btnPerms = $derived(perms.filter((p) => p.type === 'button'));
	const dataPerms = $derived(perms.filter((p) => p.type === 'data'));

	// 二级菜单（页面）选项：按按钮权限的 parent_code 分组
	const pages = $derived(
		[...new Set(btnPerms.map((p) => p.parent_code).filter(Boolean))].map((pc) => {
			const menu = menuPerms.find((m) => m.code === pc);
			return { key: pc, name: menu ? menu.name : pc };
		})
	);
	let activePage = $state('');
	$effect(() => {
		if (!activePage && pages.length) activePage = pages[0].key;
	});

	const pageBtns = $derived(btnPerms.filter((p) => p.parent_code === activePage));
	const pageKey = $derived(activePage.split(':')[1] || activePage);
	const pageData = $derived(
		dataPerms.filter((p) => p.code.startsWith(`data:${pageKey}:`))
	);

	function toggle(code) {
		selected = selected.includes(code)
			? selected.filter((c) => c !== code)
			: [...selected, code];
	}
</script>

<div class="perm-group">
	<span class="cb-title">菜单权限</span>
	{#each menuParents as p (p.code)}
		<label class="cb">
			<input type="checkbox" checked={selected.includes(p.code)} onchange={() => toggle(p.code)} />
			{p.name}
		</label>
		{#each menuPerms.filter((c) => c.parent_code === p.code) as c (c.code)}
			<label class="cb indent">
				<input type="checkbox" checked={selected.includes(c.code)} onchange={() => toggle(c.code)} />
				{c.name}
			</label>
		{/each}
	{/each}
</div>

<div class="perm-group">
	<span class="cb-title">按钮与数据权限（按二级菜单）</span>
	<select class="page-select" bind:value={activePage}>
		{#each pages as pg (pg.key)}
			<option value={pg.key}>{pg.name}</option>
		{/each}
	</select>

	<div class="sub-title">按钮 / 控件</div>
	{#each pageBtns as p (p.code)}
		<label class="cb">
			<input type="checkbox" checked={selected.includes(p.code)} onchange={() => toggle(p.code)} />
			{p.name}
		</label>
	{:else}
		<span class="muted">该菜单没有按钮权限</span>
	{/each}

	<div class="sub-title">数据权限（范围与列可见性）</div>
	{#each pageData as p (p.code)}
		<label class="cb">
			<input type="checkbox" checked={selected.includes(p.code)} onchange={() => toggle(p.code)} />
			{p.name}
		</label>
	{:else}
		<span class="muted">该菜单没有数据权限</span>
	{/each}
</div>

<style>
	.perm-group { margin-bottom: 0.8rem; }
	.cb-title { display: block; font-size: 0.85rem; color: #333; font-weight: 600; margin-bottom: 0.4rem; }
	.sub-title { font-size: 0.8rem; color: #666; margin: 0.5rem 0 0.3rem; }
	.page-select { padding: 0.3rem 0.5rem; border: 1px solid #ccc; border-radius: 4px; margin-bottom: 0.4rem; }
	.cb { display: flex; flex-direction: row; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #333; margin-bottom: 0.3rem; cursor: pointer; }
	.cb.indent { margin-left: 1.2rem; }
	.cb input { padding: 0; }
	.muted { color: #999; font-size: 0.8rem; }
</style>
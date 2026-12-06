<script>
	// 权限配置组件：左侧菜单树（一级/二级可选），右侧菜单/按钮/数据三块权限
	let { perms, selected = $bindable([]) } = $props();

	const menuPerms = $derived(perms.filter((p) => p.type === 'menu'));
	const roots = $derived(menuPerms.filter((p) => !p.parent_code));

	function childrenOf(code) {
		return menuPerms.filter((p) => p.parent_code === code);
	}

	let userActive = $state('');
	const active = $derived(userActive || roots[0]?.code || '');

	// 选中节点及其子孙菜单编码
	const nodeMenus = $derived.by(() => {
		if (!active) return [];
		const out = [];
		const walk = (c) => {
			out.push(c);
			childrenOf(c).forEach((ch) => walk(ch.code));
		};
		walk(active);
		return out;
	});
	const activeNode = $derived(menuPerms.find((m) => m.code === active));

	const nodeBtns = $derived(
		perms.filter((p) => p.type === 'button' && nodeMenus.includes(p.parent_code))
	);


	const nodeData = $derived.by(() => {
		const keys = [...new Set(nodeMenus.map((c) => c.split(':')[1]))];
		return perms.filter(
			(p) => p.type === 'data' && keys.some((k) => p.code.startsWith('data:' + k + ':'))
		);
	});

	function toggle(code) {
		selected = selected.includes(code)
			? selected.filter((c) => c !== code)
			: [...selected, code];
	}
</script>

<div class="layout">
	<div class="tree">
		<span class="cb-title">菜单</span>
		{#each roots as r (r.code)}
			<button type="button" class="node" class:on={active === r.code} onclick={() => (userActive = r.code)}>
				{r.name}
			</button>
			{#each childrenOf(r.code) as c (c.code)}
				<button type="button" class="node sub" class:on={active === c.code} onclick={() => (userActive = c.code)}>
					{c.name}
				</button>
			{/each}
		{/each}
	</div>

	<div class="blocks">
		<div class="block">
			<span class="cb-title">菜单权限{activeNode ? `（${activeNode.name}）` : ''}</span>
			{#each menuPerms.filter((m) => nodeMenus.includes(m.code)) as p (p.code)}
				<label class="cb">
					<input type="checkbox" checked={selected.includes(p.code)} onchange={() => toggle(p.code)} />
					{p.name}
				</label>
			{/each}
		</div>
		<div class="block">
			<span class="cb-title">按钮权限</span>
			{#each nodeBtns as p (p.code)}
				<label class="cb">
					<input type="checkbox" checked={selected.includes(p.code)} onchange={() => toggle(p.code)} />
					{p.name}
				</label>
			{:else}
				<span class="muted">该菜单没有按钮权限</span>
			{/each}
		</div>
		<div class="block">
			<span class="cb-title">数据权限</span>
			{#each nodeData as p (p.code)}
				<label class="cb">
					<input type="checkbox" checked={selected.includes(p.code)} onchange={() => toggle(p.code)} />
					{p.name}
				</label>
			{:else}
				<span class="muted">该菜单没有数据权限</span>
			{/each}
		</div>
	</div>
</div>

<style>
	.layout { display: flex; gap: 1rem; align-items: stretch; flex: 1; min-height: 0; }
	.tree { width: 140px; flex-shrink: 0; border-right: 1px solid #eee; padding-right: 0.8rem; overflow-y: auto; overflow-x: hidden; }
	.tree .node { display: block; width: 100%; text-align: left; padding: 0.35rem 0.5rem; border: none; background: none; border-radius: 4px; font-size: 0.85rem; color: #333; cursor: pointer; }
	.tree .node:hover { background: #f5f5f5; }
	.tree .node.on { background: #e8e8e8; color: #333; }
	.tree .node.sub { padding-left: 1.6rem; }
	.blocks { flex: 1; display: flex; flex-direction: column; gap: 0.7rem; overflow-y: auto; padding-right: 0.2rem; }
	.cb-title { display: block; font-size: 0.85rem; color: #333; font-weight: 600; margin-bottom: 0.4rem; }
	.cb { display: flex; flex-direction: row; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #333; margin-bottom: 0.3rem; cursor: pointer; }
	.cb input { padding: 0; }
	.muted { color: #999; font-size: 0.8rem; }
</style>
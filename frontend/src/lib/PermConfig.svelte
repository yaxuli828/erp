<script>
	// 权限配置组件：左侧菜单树（一级/二级可选），右侧菜单/按钮/数据三块；
	// 每个权限点三态：有权 / 无权 / 禁止（多角色合并时禁止优先）
	let { perms, states = $bindable({}), disabled = false } = $props();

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

	function st(code) {
		return states[code] || 'none';
	}
	function setState(code, v) {
		states = { ...states, [code]: v };
	}
</script>

{#snippet row(p)}
	<div class="perm-row">
		<span class="perm-name">{p.name}</span>
		<label class="radio">
			<input type="radio" name={"a-" + p.code} checked={st(p.code) === 'allow'} disabled={disabled} onchange={() => setState(p.code, 'allow')} />
			有权
		</label>
		<label class="radio">
			<input type="radio" name={"n-" + p.code} checked={st(p.code) === 'none'} disabled={disabled} onchange={() => setState(p.code, 'none')} />
			无权
		</label>
		<label class="radio">
			<input type="radio" name={"d-" + p.code} checked={st(p.code) === 'deny'} disabled={disabled} onchange={() => setState(p.code, 'deny')} />
			禁止
		</label>
	</div>
{/snippet}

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
				{@render row(p)}
			{/each}
		</div>
		<div class="block">
			<span class="cb-title">按钮权限</span>
			{#each nodeBtns as p (p.code)}
				{@render row(p)}
			{:else}
				<span class="muted">该菜单没有按钮权限</span>
			{/each}
		</div>
		<div class="block">
			<span class="cb-title">数据权限</span>
			{#each nodeData as p (p.code)}
				{@render row(p)}
			{:else}
				<span class="muted">该菜单没有数据权限</span>
			{/each}
		</div>
	</div>
</div>

<style>
	.layout { display: flex; gap: 1rem; align-items: stretch; flex: 1; min-height: 0; }
	.tree { width: 140px; flex-shrink: 0; border-right: 1px solid #eee; padding-right: 0.8rem; overflow-y: auto; overflow-x: hidden; }
	.tree .node { display: block; width: 100%; text-align: left; padding: 0.4rem 0.5rem; border: none; background: none; border-radius: 0; font-size: 0.85rem; color: #333; cursor: pointer; }
	.tree .node.on { background: #ececec; color: #333; }
	.tree .node.sub { padding-left: 1.6rem; }
	.blocks { flex: 1; display: flex; flex-direction: column; gap: 0.7rem; overflow-y: auto; padding-right: 0.2rem; }
	.cb-title { display: block; font-size: 0.85rem; color: #333; font-weight: 600; margin-bottom: 0.4rem; }
	.perm-row { display: flex; align-items: center; gap: 0.8rem; margin-bottom: 0.35rem; }
	.perm-name { min-width: 10em; font-size: 0.85rem; color: #333; }
	.radio { display: flex; align-items: center; gap: 0.25rem; font-size: 0.8rem; color: #666; cursor: pointer; }
	.radio input { padding: 0; margin: 0; }
	.muted { color: #999; font-size: 0.8rem; }
</style>
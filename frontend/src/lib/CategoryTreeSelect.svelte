<script>
	// 分类树选择器：下拉展示完整分类树（行级阶梯缩进 + 加减号，视觉与商品维护左侧分类树一致）。
	// 一级/二级灰色不可选（点行仅展开/收起），三级可选——商品只能挂三级分类。
	// 菜单 fixed 视口坐标（与 Combobox 同套路），脱离弹窗/滚动容器的 overflow 裁切，下方空间不足自动向上弹。
	// props：
	//   cats        平铺全量分类 [{id, name, level, parent_id}]
	//   value       $bindable 选中分类 id（0 = 未选）
	//   placeholder 未选时占位文案

	let {
		cats = [],
		value = $bindable(0),
		placeholder = '选择分类'
	} = $props();

	let open = $state(false);
	let expanded = $state({});
	let wrapEl = $state(null);
	let menuTop = $state(0);
	let menuLeft = $state(0);
	let menuWidth = $state(0);
	let menuMaxH = $state(320);

	const kidsSet = $derived(new Set(cats.map((c) => c.parent_id).filter(Boolean)));
	const roots = $derived(cats.filter((c) => !c.parent_id));
	const selectedName = $derived(cats.find((c) => c.id === value)?.name ?? '');

	const hasKids = (c) => kidsSet.has(c.id);
	const byParent = (pid) => cats.filter((c) => c.parent_id === pid);

	// 打开时展开选中项的祖先链，直接看到当前所在位置
	function openMenu() {
		const chain = [];
		let cur = cats.find((c) => c.id === value);
		while (cur && cur.parent_id) {
			chain.push(cur.parent_id);
			cur = cats.find((c) => c.id === cur.parent_id);
		}
		if (chain.length) expanded = { ...expanded, ...Object.fromEntries(chain.map((id) => [id, true])) };
		open = true;
	}

	function toggle(id) {
		expanded = { ...expanded, [id]: !expanded[id] };
	}

	function pick(c) {
		if (c.level !== 3) return;
		value = c.id;
		open = false;
	}

	// 菜单位置：下方空间不足且上方更宽裕时向上弹（同 Combobox.place 口径）
	function place() {
		if (!wrapEl) return;
		const r = wrapEl.getBoundingClientRect();
		const vh = window.innerHeight;
		const below = vh - r.bottom - 6;
		const above = r.top - 6;
		menuLeft = r.left;
		menuWidth = Math.max(r.width, 240);
		if (below >= 160 || below >= above) {
			menuTop = r.bottom + 2;
			menuMaxH = Math.min(320, Math.max(120, below));
		} else {
			menuMaxH = Math.min(320, Math.max(120, above));
			menuTop = r.top - 2 - menuMaxH;
		}
	}

	$effect(() => {
		if (!open) return;
		const t = setTimeout(place, 0);
		const onKey = (e) => {
			if (e.key === 'Escape') open = false;
		};
		window.addEventListener('keydown', onKey);
		return () => {
			clearTimeout(t);
			window.removeEventListener('keydown', onKey);
		};
	});
</script>

<div class="cts" bind:this={wrapEl}>
	<button
		type="button"
		class="cts-btn"
		class:empty={!selectedName}
		onclick={() => (open ? (open = false) : openMenu())}
	>
		<span class="cts-text">{selectedName || placeholder}</span>
		<svg
			class="cts-arrow"
			class:open
			width="14"
			height="14"
			viewBox="0 0 24 24"
			fill="none"
			stroke="currentColor"
			stroke-width="2"
			stroke-linecap="round"
			stroke-linejoin="round"
			aria-hidden="true"
		>
			<polyline points="6 9 12 15 18 9" />
		</svg>
	</button>
	{#if open}
		<!-- 透明遮罩：点击菜单外任意处关闭（菜单 z-index 更高，菜单内点击不受影响） -->
		<div class="cts-backdrop" onmousedown={() => (open = false)}></div>
		<div
			class="cts-menu"
			style="top:{menuTop}px;left:{menuLeft}px;width:{menuWidth}px;max-height:{menuMaxH}px"
		>
			{#each roots as r (r.id)}
				{@render node(r)}
			{:else}
				<span class="cts-none">暂无分类</span>
			{/each}
		</div>
	{/if}
</div>

{#snippet node(c)}
	<div class="tnode lv{c.level}">
		<button
			type="button"
			class="trow"
			class:parent={hasKids(c)}
			class:cur={value === c.id}
			onmousedown={(e) => e.preventDefault()}
			onclick={() => (hasKids(c) ? toggle(c.id) : pick(c))}
			title={hasKids(c) ? undefined : '商品只能挂在三级分类下'}
		>
			{#if hasKids(c)}
				<span class="ttoggle" aria-hidden="true">
					<svg width="14" height="14" viewBox="0 0 14 14">
						<rect x="1" y="1" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.2" />
						<line x1="4" y1="7" x2="10" y2="7" stroke="currentColor" stroke-width="1.2" />
						{#if !expanded[c.id]}
							<line x1="7" y1="4" x2="7" y2="10" stroke="currentColor" stroke-width="1.2" />
						{/if}
					</svg>
				</span>
			{/if}
			<span class="tname">{c.name}</span>
		</button>
	</div>
	{#if expanded[c.id]}
		{#each byParent(c.id) as ch (ch.id)}
			{@render node(ch)}
		{/each}
	{/if}
{/snippet}

<style>
	.cts { position: relative; }
	.cts-btn {
		width: 100%;
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.4rem;
		padding: 0.45rem 0.5rem;
		border: 1px solid #ccc;
		border-radius: 4px;
		background: #fff;
		font-size: 0.9rem;
		color: #333;
		cursor: pointer;
		text-align: left;
	}
	.cts-btn:hover { border-color: #1677ff; }
	.cts-btn.empty .cts-text { color: #999; }
	.cts-text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	/* 下拉箭头：展开时旋转 180° 变蓝（与 Combobox 一致） */
	.cts-arrow { flex-shrink: 0; color: #999; transition: transform 0.15s ease, color 0.15s ease; }
	.cts-arrow.open { transform: rotate(180deg); color: #1677ff; }
	/* 透明遮罩负责"点击外部关闭"；菜单层级更高 */
	.cts-backdrop { position: fixed; inset: 0; z-index: 59; }
	.cts-menu {
		position: fixed;
		overflow-y: auto;
		background: #fff;
		border: 1px solid #e5e6eb;
		border-radius: 4px;
		box-shadow: 0 2px 8px rgb(0 0 0 / 0.15);
		z-index: 60;
		padding: 0.3rem 0;
	}
	/* 树行与商品维护左侧分类树一致：行级阶梯缩进、加减号紧贴分类名 */
	.tnode { display: flex; align-items: center; }
	.tnode.lv1 { margin-left: 0; }
	.tnode.lv2 { margin-left: 12px; }
	.tnode.lv3 { margin-left: 24px; }
	.trow {
		width: 100%;
		display: flex;
		align-items: center;
		gap: 0.4rem;
		padding: 0.35rem 0.7rem 0.35rem 0.5rem;
		border: none;
		background: none;
		font-size: 0.88rem;
		color: #333;
		cursor: pointer;
		text-align: left;
	}
	.trow:hover { background: #f2f6ff; }
	/* 一/二级灰色不可选（点行仅展开/收起） */
	.trow.parent { color: #999; }
	.trow.parent:hover { background: #f5f5f5; }
	.trow.cur { color: #1677ff; font-weight: 600; }
	.ttoggle { display: inline-flex; align-items: center; color: #666; flex-shrink: 0; }
	.trow.parent .ttoggle { color: #999; }
	.tname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	.cts-none { display: block; padding: 0.5rem 0.7rem; color: #999; font-size: 0.85rem; }
</style>
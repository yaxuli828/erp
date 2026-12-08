<script>
	// 可搜索选择框：输入过滤选项、点击或回车选中，用于分类 / 单位等选择场景
	// items: [{ value, label, text?, disabled? }]；label 用于下拉展示（可含缩进），text 为选中后填入输入框的纯文本（缺省同 label）；
	// disabled 项灰色不可选（如商品挂分类时的一/二级分类，仅展示树状层级）
	// value 双向绑定选中项的 value
	// onchange?: (item) => void 选中且值变化时回调（供类型切换联动等场景）
	let {
		items = [],
		value = $bindable(),
		placeholder = '',
		onchange
	} = $props();

	let open = $state(false);
	let q = $state('');
	let wrapEl = $state(null);
	let menuEl = $state(null);
	// 菜单位置：fixed 视口坐标（脱离滚动容器的 overflow 裁切）
	let menuTop = $state(0);
	let menuLeft = $state(0);
	let menuWidth = $state(0);
	let menuMaxH = $state(220);

	const selected = $derived(items.find((i) => i.value === value) ?? null);

	const shown = $derived(
		q.trim() ? items.filter((i) => i.label.includes(q.trim())) : items
	);

	// 打开时按输入框位置计算 fixed 菜单坐标：下方空间不足且上方更宽裕时向上弹出
	function place() {
		if (!wrapEl) return;
		const r = wrapEl.getBoundingClientRect();
		const vh = window.innerHeight;
		const below = vh - r.bottom - 6;
		const above = r.top - 6;
		menuLeft = r.left;
		menuWidth = r.width;
		if (below >= 120 || below >= above) {
			menuTop = r.bottom + 2;
			menuMaxH = Math.min(220, Math.max(80, below));
		} else {
			menuMaxH = Math.min(220, Math.max(80, above));
			menuTop = r.top - 2 - menuMaxH;
		}
	}

	// 菜单渲染后二次校正（max-height 变化影响实际高度）
	$effect(() => {
		if (!open) return;
		const t = setTimeout(place, 0);
		return () => clearTimeout(t);
	});

	function choose(item) {
		if (item.disabled) return;
		const prev = value;
		value = item.value;
		open = false;
		q = '';
		if (value !== prev && onchange) onchange(item);
	}

	function onKey(e) {
		if (!open) return;
		if (e.key === 'Enter') {
			e.preventDefault();
			// 回车选第一个可选项（跳过 disabled）
			const first = shown.find((i) => !i.disabled);
			if (first) choose(first);
		} else if (e.key === 'Escape') {
			open = false;
			q = '';
		}
	}
</script>

<div class="cb" bind:this={wrapEl}>
	<input
		class="cb-input"
		value={open ? q : (selected?.text ?? selected?.label ?? '')}
		placeholder={placeholder}
		autocomplete="off"
		onfocus={() => {
			open = true;
			q = '';
		}}
		oninput={(e) => {
			q = e.currentTarget.value;
			open = true;
		}}
		onkeydown={onKey}
		onblur={() => setTimeout(() => (open = false), 120)}
	/>
	<!-- 右侧下拉箭头指示（装饰性，点击穿透到输入框） -->
	<svg
		class="cb-arrow"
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
	{#if open}
		<div class="cb-menu" bind:this={menuEl} style="top:{menuTop}px;left:{menuLeft}px;width:{menuWidth}px;max-height:{menuMaxH}px">
			{#each shown as it (it.value)}
				<button
					type="button"
					class:cur={it.value === value}
					class:dis={it.disabled}
					disabled={it.disabled}
					onmousedown={(e) => {
						e.preventDefault();
						choose(it);
					}}
				>
					{it.label}
				</button>
			{:else}
				<span class="cb-empty">无匹配项</span>
			{/each}
		</div>
	{/if}
</div>

<style>
	.cb { position: relative; }
	.cb-input { width: 100%; padding: 0.45rem 1.7rem 0.45rem 0.45rem; border: 1px solid #ccc; border-radius: 4px; box-sizing: border-box; }
	.cb-input:focus { outline: none; border-color: #1677ff; }
	/* 下拉箭头：右侧固定位置，展开时旋转 180° */
	.cb-arrow { position: absolute; right: 0.5rem; top: 50%; transform: translateY(-50%); color: #999; pointer-events: none; transition: transform 0.15s ease, color 0.15s ease; }
	.cb-arrow.open { transform: translateY(-50%) rotate(180deg); color: #1677ff; }
	/* fixed 定位 + 视口坐标：脱离滚动容器 overflow 裁切，空间不足自动向上弹出 */
	.cb-menu { position: fixed; overflow-y: auto; background: #fff; border: 1px solid #e5e6eb; border-radius: 4px; box-shadow: 0 2px 8px rgb(0 0 0 / 0.15); z-index: 60; padding: 0.2rem 0; }
	.cb-menu button { display: block; width: 100%; text-align: left; padding: 0.4rem 0.7rem; border: none; background: none; font-size: 0.85rem; color: #333; cursor: pointer; }
	.cb-menu button:hover, .cb-menu button.cur { background: #f2f6ff; color: #1677ff; }
	/* disabled 项：灰色不可选，仅展示层级结构 */
	.cb-menu button.dis, .cb-menu button.dis:hover { color: #bbb; background: none; cursor: not-allowed; }
	.cb-empty { display: block; padding: 0.4rem 0.7rem; color: #999; font-size: 0.85rem; }
</style>
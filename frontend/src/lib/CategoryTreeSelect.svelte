<script>
	// 分类树选择器：下拉展示完整分类树（行级阶梯缩进 + 加减号，视觉与商品维护左侧分类树一致）。
	// 一级/二级灰色不可选（点行仅展开/收起），三级可选——商品只能挂三级分类。
	// 搜索直接在触发框内进行（无独立搜索框）：点框/聚焦即展开并全选文本，输入即按名称过滤
	// （大小写不敏感），命中项连同祖先路径与下级子树一起展示（强制展开），回车选中首个命中的
	// 三级分类；失焦未选中时恢复显示已选分类名。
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
	let q = $state('');
	let inputEl = $state(null);

	const kidsSet = $derived(new Set(cats.map((c) => c.parent_id).filter(Boolean)));
	const roots = $derived(cats.filter((c) => !c.parent_id));
	const selectedName = $derived(cats.find((c) => c.id === value)?.name ?? '');

	const hasKids = (c) => kidsSet.has(c.id);
	const byParent = (pid) => cats.filter((c) => c.parent_id === pid);

	// ---- 搜索模式 ----
	const query = $derived(q.trim().toLowerCase());
	const searchMode = $derived(query.length > 0);
	// 展示集合 = 命中项 + 其全部祖先（路径上下文）+ 其全部下级（命中一/二级时可直接选其下三级）
	const shownSet = $derived.by(() => {
		const set = new Set();
		if (!query) return set;
		for (const m of cats.filter((c) => c.name.toLowerCase().includes(query))) {
			set.add(m.id);
			let cur = m;
			while (cur && cur.parent_id && !set.has(cur.parent_id)) {
				set.add(cur.parent_id);
				cur = cats.find((c) => c.id === cur.parent_id);
			}
			const stack = [m.id];
			while (stack.length) {
				for (const ch of byParent(stack.pop())) {
					if (!set.has(ch.id)) {
						set.add(ch.id);
						stack.push(ch.id);
					}
				}
			}
		}
		return set;
	});
	const searchRoots = $derived(roots.filter((r) => shownSet.has(r.id)));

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

	// 触发框聚焦：展开菜单并全选文本，直接键入即替换为过滤词
	function onInputFocus() {
		openMenu();
		q = '';
		inputEl?.select();
	}

	// 失焦未选中：关闭菜单并把框内文字恢复为已选分类名（placeholder 兜底）
	function onInputBlur() {
		closeMenu();
		if (inputEl) inputEl.value = selectedName || '';
	}

	// 箭头按钮：菜单已开则收起；否则聚焦触发框展开（preventDefault 保持输入焦点）
	function onArrowMousedown(e) {
		e.preventDefault();
	}
	function onArrowClick() {
		if (open) {
			closeMenu();
		} else {
			inputEl?.focus();
		}
	}

	function toggle(id) {
		expanded = { ...expanded, [id]: !expanded[id] };
	}

	function closeMenu() {
		open = false;
		q = '';
	}

	function pick(c) {
		if (c.level !== 3) return;
		value = c.id;
		closeMenu();
		// 行点击经 mousedown preventDefault 未触发失焦，此处手动恢复框内文字为已选分类名；
		// 再主动失焦，避免"菜单已关但输入框仍聚焦"时再点输入框不触发 focus、菜单无法重新展开
		if (inputEl) {
			inputEl.value = cats.find((x) => x.id === value)?.name ?? '';
			inputEl.blur();
		}
	}

	// 搜索模式下回车：直接选中第一个命中的三级分类
	function pickFirst() {
		if (!searchMode) return;
		const first = cats.find((c) => c.level === 3 && c.name.toLowerCase().includes(query));
		if (first) pick(first);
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
		// 点击外部关闭：document 级判定，菜单/触发按钮（DOM 上都在 wrapEl 内）一律不关，
		// 不依赖全屏遮罩的命中测试——× 清空等菜单内小目标点击绝不会被误判为"外部点击"
		const onDocDown = (e) => {
			if (wrapEl && !wrapEl.contains(e.target)) closeMenu();
		};
		const onKey = (e) => {
			if (e.key === 'Escape') closeMenu();
		};
		document.addEventListener('mousedown', onDocDown);
		window.addEventListener('keydown', onKey);
		return () => {
			clearTimeout(t);
			document.removeEventListener('mousedown', onDocDown);
			window.removeEventListener('keydown', onKey);
		};
	});
</script>

<div class="cts" bind:this={wrapEl}>
	<div class="cts-box" class:open>
		<input
			type="text"
			class="cts-input"
			class:empty={!selectedName}
			bind:this={inputEl}
			value={selectedName || ''}
			placeholder={placeholder}
			autocomplete="off"
			role="combobox"
			aria-expanded={open}
			onfocus={onInputFocus}
			onblur={onInputBlur}
			oninput={(e) => (q = e.currentTarget.value)}
			onkeydown={(e) => {
				if (e.key === 'Enter') {
					e.preventDefault();
					pickFirst();
				}
			}}
		/>
		<button type="button" class="cts-arrow-btn" onmousedown={onArrowMousedown} onclick={onArrowClick} tabindex="-1" aria-label="展开分类">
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
	</div>
	{#if open}
		<div
			class="cts-menu"
			class:search={searchMode}
			style="top:{menuTop}px;left:{menuLeft}px;width:{menuWidth}px;max-height:{menuMaxH}px"
		>
			{#if searchMode && shownSet.size === 0}
				<span class="cts-none">无匹配分类</span>
			{:else}
				{#each searchMode ? searchRoots : roots as r (r.id)}
					{@render node(r)}
				{:else}
					<span class="cts-none">暂无分类</span>
				{/each}
			{/if}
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
			onclick={() => (searchMode ? pick(c) : hasKids(c) ? toggle(c.id) : pick(c))}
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
	{#if expanded[c.id] || searchMode}
		{#each searchMode ? byParent(c.id).filter((ch) => shownSet.has(ch.id)) : byParent(c.id) as ch (ch.id)}
			{@render node(ch)}
		{/each}
	{/if}
{/snippet}

<style>
	.cts { position: relative; }
	/* 触发框：input + 箭头按钮拼成整框；外观与弹窗内 input/Combobox 保持一致 */
	.cts-box {
		display: flex;
		align-items: center;
		border: 1px solid #ccc;
		border-radius: 4px;
		background: #fff;
		cursor: text;
	}
	.cts-box:hover { border-color: #1677ff; }
	.cts-box.open { border-color: #1677ff; }
	.cts-input {
		flex: 1;
		min-width: 0;
		border: none;
		outline: none;
		background: none;
		padding: 0.45rem 0 0.45rem 0.5rem;
		/* 不设 font-size/family：与弹窗内 input/Combobox（同为 UA 默认控件字体）保持一致 */
		color: #333;
		cursor: text;
	}
	.cts-input.empty::placeholder { color: #999; }
	.cts-arrow-btn {
		border: none;
		background: none;
		padding: 0 0.4rem 0 0.2rem;
		display: flex;
		align-items: center;
		cursor: pointer;
	}
	/* 下拉箭头：展开时旋转 180° 变蓝（与 Combobox 一致） */
	.cts-arrow { flex-shrink: 0; color: #999; transition: transform 0.15s ease, color 0.15s ease; }
	.cts-arrow.open { transform: rotate(180deg); color: #1677ff; }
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
	/* 搜索模式：树强制展开，一/二级行仅作路径展示，不响应点击 */
	.cts-menu.search .trow.parent { cursor: default; }
	.cts-menu.search .trow.parent:hover { background: none; }
	.ttoggle { display: inline-flex; align-items: center; color: #666; flex-shrink: 0; }
	.trow.parent .ttoggle { color: #999; }
	.tname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	.cts-none { display: block; padding: 0.5rem 0.7rem; color: #999; font-size: 0.85rem; }
</style>
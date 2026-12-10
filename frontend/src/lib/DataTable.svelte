<script>
	// 通用数据表格：序号列 + 可配置列（显示/排序/列权限）+ 可选操作固定列 + 列设置齿轮
	// 列配置按登录账号隔离存 localStorage
	import { session } from '$lib/session.svelte.js';

	let {
		columns, // [{key, label, perm?, fixedLast?, width?}]；width 仅在 fixed 模式生效（如 '9%'）
		rows,
		storageKey,
		renderCell, // snippet: ({row, col})
		colsPerm = '', // 齿轮按钮权限码（空=不门控）
		indexOffset = 0,
		showIndex = true,
		emptyText = '暂无数据',
		fixed = false, // 固定列宽模式：table-layout:fixed + 各列显式宽度，切换数据/筛选时列宽不再抖动
		indexWidth = '4%', // fixed 模式下序号列宽
		opsWidth = '9%' // fixed 模式下操作列宽
	} = $props();

	function currentUsername() {
		try {
			const token = localStorage.getItem('erp_token');
			if (!token) return 'anon';
			let b64 = token.split('.')[1].replace(/-/g, '+').replace(/_/g, '/');
			b64 += '='.repeat((4 - (b64.length % 4)) % 4);
			const payload = JSON.parse(atob(b64));
			return payload.username || 'anon';
		} catch {
			return 'anon';
		}
	}

	const COL_KEY = `erp_${storageKey}_columns_${currentUsername()}`;
	const configCols = $derived(columns.filter((c) => !c.fixedLast));

	// 合并已存配置与列定义：保留用户顺序，新增列按定义位置插入（相对其前邻列），已删除列丢弃
	function initialCols() {
		let stored = [];
		try {
			const raw = localStorage.getItem(COL_KEY);
			if (raw) {
				const parsed = JSON.parse(raw);
				if (Array.isArray(parsed)) stored = parsed.filter((c) => columns.some((d) => d.key === c.key));
			}
		} catch {}
		const merged = stored
			.filter((s) => configCols.some((d) => d.key === s.key))
			.map((s) => ({ key: s.key, visible: s.visible !== false }));
		for (const c of configCols) {
			if (merged.some((m) => m.key === c.key)) continue;
			// 插入到已存顺序中"其前邻列"之后；找不到前邻则直接追加（首列即新列的场景）
			const idx = configCols.indexOf(c);
			let at = -1;
			for (let j = idx - 1; j >= 0; j--) {
				const pos = merged.findIndex((m) => m.key === configCols[j].key);
				if (pos !== -1) {
					at = pos + 1;
					break;
				}
			}
			if (at === -1) merged.push({ key: c.key, visible: true });
			else merged.splice(at, 0, { key: c.key, visible: true });
		}
		return merged;
	}

	let colConfig = $state(initialCols());

	function saveCols() {
		localStorage.setItem(COL_KEY, JSON.stringify(colConfig));
	}
	function toggleCol(col) {
		col.visible = !col.visible;
		saveCols();
	}
	function reorder(from, to) {
		if (from === to || from < 0 || to < 0 || from >= colConfig.length || to >= colConfig.length) return;
		const arr = colConfig;
		const [item] = arr.splice(from, 1);
		arr.splice(to, 0, item);
		colConfig = [...arr];
		saveCols();
	}

	let dragIndex = $state(-1);
	let dragOver = $state(-1);
	let showCols = $state(false);

	const colDefs = $derived(Object.fromEntries(columns.map((c) => [c.key, c])));
	const visibleCols = $derived(colConfig.filter((c) => c.visible));
	const shownCols = $derived(
		visibleCols
			.map((c) => colDefs[c.key])
			.filter((def) => def && (!def.perm || session.can(def.perm)))
	);
	const opsCol = $derived(columns.find((c) => c.fixedLast));
	const gearOk = $derived(!colsPerm || session.can(colsPerm));

	const hasRows = $derived(rows.length > 0);

	// ---- 占位行：固定高度列表里数据不足时，用交替色空行把下方空白补满 ----
	// 占位行是真实 <tr>，自动套用既有 tbody tr:nth-child(even) 斑马纹规则，无需单独配色
	const totalCols = $derived(shownCols.length + (opsCol ? 1 : 0) + (showIndex ? 1 : 0));
	let scrollEl = $state(/** @type {HTMLElement | null} */ (null));
	let fillerCount = $state(0);
	let fillerH = $state(0);

	function recomputeFiller() {
		if (!scrollEl) return;
		const thead = scrollEl.querySelector('thead');
		const tbody = scrollEl.querySelector('tbody');
		if (!thead || !tbody) return;
		// 只数真实行（数据行或空提示行），排除上一轮渲染的占位行，避免自激
		const realRows = tbody.querySelectorAll('tr:not(.filler)');
		if (realRows.length === 0) {
			fillerCount = 0;
			return;
		}
		// 行高取首个真实行实测值（含操作列按钮的行更高，实测才能对齐）
		const h = realRows[0].getBoundingClientRect().height;
		if (!h) return;
		const avail = scrollEl.clientHeight - thead.getBoundingClientRect().height;
		const fit = Math.floor(avail / h);
		fillerH = h;
		fillerCount = Math.max(0, fit - realRows.length);
	}

	$effect(() => {
		// 依赖数据 / 列配置：变化后重算占位行数；容器尺寸变化（窗口缩放等）由 ResizeObserver 触发
		void rows;
		void shownCols;
		if (!scrollEl) return;
		const raf = requestAnimationFrame(recomputeFiller);
		const ro = new ResizeObserver(recomputeFiller);
		ro.observe(scrollEl);
		return () => {
			cancelAnimationFrame(raf);
			ro.disconnect();
		};
	});
</script>

<div class="table-card" class:with-gear={gearOk}>
	{#if gearOk}
		<button class="gear-btn" title="列设置" onclick={() => (showCols = true)} aria-label="列设置">
			<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
				<circle cx="12" cy="12" r="3" />
				<path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
			</svg>
		</button>
	{/if}
	<div class="table-scroll" bind:this={scrollEl}>
		<table class:fixed>
			<thead>
				<tr>
					{#if showIndex}<th style={fixed ? `width:${indexWidth}` : undefined}>序号</th>{/if}
					{#each shownCols as col (col.key)}
						<th class:c-center={col.center} style={fixed && col.width ? `width:${col.width}` : undefined}>{col.label}</th>
					{/each}
					{#if opsCol && hasRows}<th style={fixed ? `width:${opsWidth}` : undefined}>操作</th>{/if}
				</tr>
			</thead>
			<tbody>
				{#if hasRows}
					{#each rows as row, i (row.id)}
						<tr>
							{#if showIndex}<td>{indexOffset + i + 1}</td>{/if}
							{#each shownCols as col (col.key)}
								<td class:c-center={col.center}>{@render renderCell({ row, col })}</td>
							{/each}
							{#if opsCol}
								<td class="ops">{@render renderCell({ row, col: opsCol })}</td>
							{/if}
						</tr>
					{/each}
				{:else}
					<tr><td colspan={totalCols} class="muted">{emptyText}</td></tr>
				{/if}
				{#each { length: fillerCount } as _, fi (fi)}
					<tr class="filler" aria-hidden="true"><td colspan={totalCols} style="height:{fillerH}px"></td></tr>
				{/each}
			</tbody>
		</table>
	</div>
</div>

{#if showCols}
	<div class="overlay" onclick={() => (showCols = false)} ondragover={(e) => e.preventDefault()} ondrop={(e) => e.preventDefault()}>
		<div class="modal" role="dialog" aria-modal="true" onclick={(e) => e.stopPropagation()}>
			<h2>列设置</h2>
			<p class="hint">勾选要显示的列，拖动调整顺序</p>
			{#each colConfig as col, i (col.key)}
				<div
					class="col-row"
					class:dragging={dragIndex === i}
					class:dragover={dragOver === i && dragIndex !== i}
					draggable="true"
					ondragstart={(e) => { e.dataTransfer.setData('text/plain', ''); dragIndex = i; }}
					ondragover={(e) => { e.preventDefault(); dragOver = i; }}
					ondragend={() => { dragIndex = -1; dragOver = -1; }}
					ondrop={(e) => { e.preventDefault(); reorder(dragIndex, i); dragIndex = -1; dragOver = -1; }}
				>
					<span class="grip">⋮</span>
					<label class="cb">
						<input type="checkbox" checked={col.visible} onchange={() => toggleCol(col)} />
						{colDefs[col.key]?.label ?? col.key}
					</label>
				</div>
			{/each}
			<div class="actions">
				<button onclick={() => (showCols = false)}>关闭</button>
			</div>
		</div>
	</div>
{/if}

<style>
	.table-card { background: #fff; border-radius: 8px; box-shadow: 0 1px 4px rgb(0 0 0 / 0.06); position: relative; }
	/* 横向溢出滚动放在内层，保证齿轮按钮固定在卡片右上角、不随表格滚走 */
	/* scrollbar-gutter: stable 常留滚动条占位：切换分类/搜索时滚动条出现或消失
	   不再引起表格宽度 15px 跳变（表头与列整体「漂移」） */
	.table-scroll { overflow-x: auto; scrollbar-gutter: stable; }
	/* 齿轮右偏移预留滚动条宽度（约 15px），有纵向滚动条时不被遮挡；末列表头同步加 padding 避让 */
	.with-gear thead th:last-child { padding-right: 3.3rem; }
	.gear-btn { position: absolute; top: 0.55rem; right: 1.5rem; background: none; border: none; padding: 2px; cursor: pointer; color: #999; display: inline-flex; z-index: 5; }
	.gear-btn:hover { color: #1677ff; }
	table { border-collapse: separate; border-spacing: 0; width: 100%; }
	/* 固定列宽模式：列宽由首行/col 显式宽度决定，不随内容变化（切换分类/搜索/翻页时列宽稳定不抖动）；
	   超宽内容以省略号截断，操作列按钮不截断 */
	table.fixed { table-layout: fixed; }
	table.fixed th, table.fixed td { overflow: hidden; text-overflow: ellipsis; }
	table.fixed td.ops { overflow: visible; }
	/* 行高统一固定 32px（较上一档 40px 减 20%）：垂直 padding 去掉、内容垂直居中，
	   各行内容高低不再撑差行高；斑马纹/占位行按行高自动跟随 */
	th { background: #f5f7fa; color: #666; font-size: 13px; font-weight: 600; text-align: left; padding: 0.4rem 0.9rem; white-space: nowrap; }
	td { height: 32px; box-sizing: border-box; padding: 0 0.9rem; border-bottom: 1px solid #f0f0f0; font-size: 13px; white-space: nowrap; }
	tbody tr:last-child td { border-bottom: none; }
	tbody tr:nth-child(even) td { background: #fafafa; }
	tbody tr:not(.filler):hover td { background: #f0f7ff; }
	/* 占位行：无内边距、按实测行高撑开，高度含底边框，与真实行对齐；斑马纹由 nth-child 规则自动套用 */
	tbody tr.filler td { padding: 0; box-sizing: border-box; }
	.ops { white-space: nowrap; }
	.ops :global(button) { padding: 0.25rem 0.7rem; font-size: 13px; background: #fff; border: 1px solid #d9d9d9; border-radius: 4px; color: #1677ff; cursor: pointer; margin-right: 0.3rem; }
	.ops :global(button.danger) { color: #ff4d4f; }
	.ops :global(button:hover) { border-color: currentColor; }
	.muted { color: #999; font-size: 13px; }
	.overlay { position: fixed; inset: 0; background: rgb(0 0 0 / 0.35); display: flex; align-items: center; justify-content: center; z-index: 50; }
	.modal { background: #fff; border-radius: 8px; padding: 1.2rem 1.4rem; width: 320px; max-width: 92vw; max-height: 80vh; overflow-y: auto; box-shadow: 0 4px 20px rgb(0 0 0 / 0.18); }
	.modal h2 { font-size: 1rem; margin: 0 0 0.4rem; }
	.hint { font-size: 0.8rem; color: #999; margin: 0 0 0.8rem; }
	.col-row { display: flex; align-items: center; gap: 0.5rem; padding: 0.35rem 0.3rem; border: 1px solid transparent; border-radius: 4px; }
	.col-row.dragging { opacity: 0.5; }
	.col-row.dragover { border-color: #1677ff; background: #f0f7ff; }
	.grip { cursor: grab; color: #bbb; font-size: 0.9rem; }
	.cb { display: flex; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #333; cursor: pointer; }
	.cb input { padding: 0; }
	.modal .actions { display: flex; justify-content: flex-end; margin-top: 0.8rem; }
	.modal .actions button { padding: 0.35rem 0.9rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
</style>
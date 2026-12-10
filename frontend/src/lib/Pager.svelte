<script>
	// 列表底部统一分页条：右对齐，所有列表页复用（样式对齐 DESIGN.md：13px、4px 圆角、#d9d9d9 边框）
	// 每页条数用自定义下拉（非原生 select）：原生弹层跟随系统深色模式出现黑底，与浅色规范冲突
	let {
		page = $bindable(1),
		pageSize = $bindable(200),
		total = 0,
		pageSizes = [200, 400, 800, 1000]
	} = $props();

	const totalPages = $derived(Math.max(1, Math.ceil(total / pageSize)));

	let sizeOpen = $state(false);
	function pickSize(s) {
		pageSize = s;
		page = 1;
		sizeOpen = false;
	}
</script>

<div class="pager">
	<span class="per-page">每页显示
		<button type="button" class="pg-trigger" aria-haspopup="listbox" aria-expanded={sizeOpen} onclick={() => (sizeOpen = !sizeOpen)}>
			{pageSize}
			<svg width="10" height="6" viewBox="0 0 10 6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M1 1l4 4 4-4" /></svg>
		</button>
		{#if sizeOpen}
			<!-- 透明遮罩负责点击外部关闭；菜单向上弹出（分页条贴页面底部，向下会出屏） -->
			<span class="pg-mask" onclick={() => (sizeOpen = false)}></span>
			<span class="pg-menu" role="listbox">
				{#each pageSizes as s (s)}
					<button type="button" role="option" aria-selected={s === pageSize} class:cur={s === pageSize} onclick={() => pickSize(s)}>{s}</button>
				{/each}
			</span>
		{/if}
	</span>
	<span>共 {total} 条</span>
	<button type="button" disabled={page <= 1} onclick={() => page--}>上一页</button>
	<span>第 {page} / {totalPages} 页</span>
	<button type="button" disabled={page >= totalPages} onclick={() => page++}>下一页</button>
</div>

<style>
	.pager { display: flex; align-items: center; justify-content: flex-end; gap: 0.8rem; margin-top: 0.8rem; font-size: 13px; color: #666; }
	.per-page { position: relative; display: inline-flex; align-items: center; gap: 0.4rem; }
	/* 触发器与输入框同规格：白底 #ccc 边框 4px 圆角，hover 变主色 */
	.pg-trigger { display: inline-flex; align-items: center; gap: 0.5rem; padding: 0.3rem 0.5rem; border: 1px solid #ccc; border-radius: 4px; background: #fff; font-size: 13px; color: #333; cursor: pointer; }
	.pg-trigger:hover { border-color: #1677ff; }
	.pg-mask { position: fixed; inset: 0; z-index: 59; }
	/* 下拉菜单对齐 DESIGN.md 下拉规范：白底 #e5e6eb 边框 4px 圆角轻阴影，hover/选中 #f2f6ff 底蓝字 */
	.pg-menu { position: absolute; bottom: calc(100% + 4px); right: 0; z-index: 60; min-width: 76px; display: flex; flex-direction: column; background: #fff; border: 1px solid #e5e6eb; border-radius: 4px; box-shadow: 0 2px 8px rgb(0 0 0 / 0.15); padding: 0.2rem 0; }
	.pg-menu button { padding: 0.3rem 0.7rem; border: none; background: none; font-size: 13px; color: #333; text-align: left; cursor: pointer; }
	.pg-menu button:hover { background: #f2f6ff; color: #1677ff; }
	.pg-menu button.cur { color: #1677ff; font-weight: 600; }
	/* 仅直接子级按钮（上/下一页）套分页按钮样式，避免覆盖触发器与菜单项 */
	.pager > button { padding: 0.3rem 0.7rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager > button:disabled { opacity: 0.5; cursor: default; }
</style>
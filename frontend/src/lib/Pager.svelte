<script>
	// 列表底部统一分页条：右对齐，所有列表页复用（样式对齐 DESIGN.md：13px、4px 圆角、#d9d9d9 边框）
	let {
		page = $bindable(1),
		pageSize = $bindable(100),
		total = 0,
		pageSizes = [200, 400, 800, 1000]
	} = $props();

	const totalPages = $derived(Math.max(1, Math.ceil(total / pageSize)));
</script>

<div class="pager">
	<label>每页显示
		<select bind:value={pageSize} onchange={() => (page = 1)}>
			{#each pageSizes as s (s)}<option value={s}>{s}</option>{/each}
		</select>
	</label>
	<span>共 {total} 条</span>
	<button type="button" disabled={page <= 1} onclick={() => page--}>上一页</button>
	<span>第 {page} / {totalPages} 页</span>
	<button type="button" disabled={page >= totalPages} onclick={() => page++}>下一页</button>
</div>

<style>
	.pager { display: flex; align-items: center; justify-content: flex-end; gap: 0.8rem; margin-top: 0.8rem; font-size: 13px; color: #666; }
	.pager select { padding: 0.3rem 0.5rem; border: 1px solid #ccc; border-radius: 4px; }
	.pager button { padding: 0.3rem 0.7rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager button:disabled { opacity: 0.5; cursor: default; }
</style>
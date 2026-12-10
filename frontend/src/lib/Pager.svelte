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
	/* 下拉箭头自定义：appearance:none + 背景 SVG，箭头贴右缘、与文字间距紧凑；
	   原生箭头位置不可控（浏览器保留的箭头区会把箭头推得偏右） */
	.pager select {
		padding: 0.3rem 1.5rem 0.3rem 0.5rem;
		border: 1px solid #ccc;
		border-radius: 4px;
		appearance: none;
		-webkit-appearance: none;
		background: #fff url('data:image/svg+xml;utf8,<svg xmlns="http://www.w3.org/2000/svg" width="10" height="6" viewBox="0 0 10 6"><path d="M1 1l4 4 4-4" fill="none" stroke="%23666" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>') no-repeat right 0.5rem center;
	}
	.pager button { padding: 0.3rem 0.7rem; border: 1px solid #d9d9d9; border-radius: 4px; background: #fff; cursor: pointer; }
	.pager button:disabled { opacity: 0.5; cursor: default; }
</style>
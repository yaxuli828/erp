<script>
	// 可搜索选择框：输入过滤选项、点击或回车选中，用于分类 / 单位等选择场景
	// items: [{ value, label, text? }]；label 用于下拉展示（可含缩进），text 为选中后填入输入框的纯文本（缺省同 label）
	// value 双向绑定选中项的 value
	let {
		items = [],
		value = $bindable(),
		placeholder = ''
	} = $props();

	let open = $state(false);
	let q = $state('');

	const selected = $derived(items.find((i) => i.value === value) ?? null);

	const shown = $derived(
		q.trim() ? items.filter((i) => i.label.includes(q.trim())) : items
	);

	function choose(item) {
		value = item.value;
		open = false;
		q = '';
	}

	function onKey(e) {
		if (e.key === 'Enter') {
			e.preventDefault();
			if (shown.length) choose(shown[0]);
		} else if (e.key === 'Escape') {
			open = false;
			q = '';
		}
	}
</script>

<div class="cb">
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
	{#if open}
		<div class="cb-menu">
			{#each shown as it (it.value)}
				<button
					type="button"
					class:cur={it.value === value}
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
	.cb-input { width: 100%; padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; box-sizing: border-box; }
	.cb-input:focus { outline: none; border-color: #1677ff; }
	.cb-menu { position: absolute; top: calc(100% + 2px); left: 0; right: 0; max-height: 220px; overflow-y: auto; background: #fff; border: 1px solid #e5e6eb; border-radius: 4px; box-shadow: 0 2px 8px rgb(0 0 0 / 0.15); z-index: 30; padding: 0.2rem 0; }
	.cb-menu button { display: block; width: 100%; text-align: left; padding: 0.4rem 0.7rem; border: none; background: none; font-size: 0.85rem; color: #333; cursor: pointer; }
	.cb-menu button:hover, .cb-menu button.cur { background: #f2f6ff; color: #1677ff; }
	.cb-empty { display: block; padding: 0.4rem 0.7rem; color: #999; font-size: 0.85rem; }
</style>
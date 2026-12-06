<script>
	let health = $state(null);
	let items = $state([]);
	let error = $state('');
	let newName = $state('');
	let newQty = $state(0);
	let loading = $state(false);

	async function refresh() {
		error = '';
		try {
			health = await fetch('/api/health').then((r) => r.json());
			const res = await fetch('/api/items');
			if (res.ok) {
				items = await res.json();
			} else if (res.status === 503) {
				items = [];
			} else {
				items = [];
			}
		} catch (e) {
			error = `无法连接后端：${e}`;
		}
	}

	async function addItem() {
		if (!newName.trim()) return;
		loading = true;
		try {
			const res = await fetch('/api/items', {
				method: 'POST',
				headers: { 'Content-Type': 'application/json' },
				body: JSON.stringify({ name: newName.trim(), quantity: Number(newQty) || 0 })
			});
			if (!res.ok) {
				const body = await res.json().catch(() => ({}));
				throw new Error(body.error || `HTTP ${res.status}`);
			}
			newName = '';
			newQty = 0;
			await refresh();
		} catch (e) {
			error = String(e.message || e);
		} finally {
			loading = false;
		}
	}

	async function removeItem(id) {
		try {
			await fetch(`/api/items/${id}`, { method: 'DELETE' });
			await refresh();
		} catch (e) {
			error = String(e);
		}
	}

	refresh();
</script>

<main>
	<h1>ERP 系统</h1>

	<section class="status">
		<h2>服务状态</h2>
		{#if health}
			<p>
				服务：{health.status === 'ok' ? '✅ 正常' : '⚠️ ' + health.status}
				· 数据库：{health.database === 'up' ? '✅ 已连接' : '❌ 未连接'}
			</p>
			{#if health.database === 'down' && health.detail}
				<p class="muted">{health.detail}</p>
			{/if}
	{:else}
			<p class="muted">检测中…</p>
	{/if}
	</section>

	{#if error}
		<p class="error">{error}</p>
	{/if}

	<section>
		<h2>示例条目（items）</h2>
		<form onsubmit={(e) => { e.preventDefault(); addItem(); }}>
			<input bind:value={newName} placeholder="名称" />
			<input bind:value={newQty} type="number" min="0" style="width: 6rem" />
			<button disabled={loading}>添加</button>
		</form>

		{#if items.length}
			<table>
				<thead>
					<tr><th>ID</th><th>名称</th><th>数量</th><th>创建时间</th><th></th></tr>
				</thead>
				<tbody>
					{#each items as item (item.id)}
						<tr>
							<td>{item.id}</td>
							<td>{item.name}</td>
							<td>{item.quantity}</td>
							<td>{item.created_at ?? '-'}</td>
							<td><button onclick={() => removeItem(item.id)}>删除</button></td>
						</tr>
					{/each}
				</tbody>
			</table>
		{:else}
			<p class="muted">暂无数据。数据库未初始化时，请先运行 docker compose up -d 并执行迁移脚本。</p>
		{/if}
	</section>
</main>

<style>
	main {
		max-width: 720px;
		margin: 2rem auto;
		padding: 0 1rem;
		font-family: system-ui, sans-serif;
	}
	h1 { font-size: 1.6rem; }
	section { margin-bottom: 2rem; }
	table { border-collapse: collapse; width: 100%; }
	th, td { border-bottom: 1px solid #ddd; padding: 0.4rem 0.6rem; text-align: left; }
	form { display: flex; gap: 0.5rem; margin-bottom: 1rem; }
	input { padding: 0.4rem; border: 1px solid #ccc; border-radius: 4px; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	.muted { color: #888; }
	.error { color: #c0392b; }
</style>
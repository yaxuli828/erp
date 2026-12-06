<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';

	let health = $state(null);
	let items = $state([]);
	let error = $state('');
	let newName = $state('');
	let newQty = $state(0);
	let loading = $state(false);

	async function refresh() {
		error = '';
		try {
			health = await api('/api/health');
			items = await api('/api/items');
		} catch (e) {
			if (e.status === 401) {
				await goto('/login');
				return;
			}
			error = e.message;
		}
	}

	async function addItem() {
		if (!newName.trim()) return;
		loading = true;
		try {
			await api('/api/items', {
				method: 'POST',
				body: JSON.stringify({ name: newName.trim(), quantity: Number(newQty) || 0 })
			});
			newName = '';
			newQty = 0;
			await refresh();
		} catch (e) {
			error = e.message;
		} finally {
			loading = false;
		}
	}

	async function removeItem(id) {
		try {
			await api(`/api/items/${id}`, { method: 'DELETE' });
			await refresh();
		} catch (e) {
			error = e.message;
		}
	}

	refresh();
</script>

<h1>仪表盘</h1>

<section class="status">
	<h2>服务状态</h2>
	{#if health}
		<p>
			服务：{health.status === 'ok' ? '✅ 正常' : '⚠️ ' + health.status}
			· 数据库：{health.database === 'up' ? '✅ 已连接' : '❌ 未连接'}
		</p>
	{:else}
		<p class="muted">检测中…</p>
	{/if}
</section>

{#if error}<p class="error">{error}</p>{/if}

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
		<p class="muted">暂无数据</p>
	{/if}
</section>

<style>
	h1 { font-size: 1.4rem; }
	section { margin-bottom: 1.5rem; }
	table { border-collapse: collapse; width: 100%; }
	th, td { border-bottom: 1px solid #ddd; padding: 0.4rem 0.6rem; text-align: left; }
	form { display: flex; gap: 0.5rem; margin-bottom: 1rem; }
	input { padding: 0.4rem; border: 1px solid #ccc; border-radius: 4px; }
	input:focus { outline: none; border-color: #1677ff; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	.muted { color: #888; }
	.error { color: #c0392b; }
</style>
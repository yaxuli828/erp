<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';

	let health = $state(null);
	let error = $state('');

	async function refresh() {
		error = '';
		try {
			health = await api('/api/health');
		} catch (e) {
			if (e.status === 401) {
				await goto('/login');
				return;
			}
			error = e.message;
		}
	}

	refresh();
</script>

<h1>仪表盘</h1>

{#if error}<p class="error">{error}</p>{/if}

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

<style>
	h1 { font-size: 1.4rem; }
	section { margin-bottom: 1.5rem; }
	.muted { color: #888; }
	.error { color: #c0392b; }
</style>
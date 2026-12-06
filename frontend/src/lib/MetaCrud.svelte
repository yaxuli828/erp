<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';

	let { kind, title } = $props();

	let list = $state([]);
	let error = $state('');
	let showForm = $state(false);
	let editId = $state(0);
	let saving = $state(false);
	let form = $state({ name: '', remark: '' });

	async function load() {
		try {
			list = await api(`/api/${kind}`);
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else error = e.message;
		}
	}

	function startCreate() {
		editId = 0;
		form = { name: '', remark: '' };
		showForm = true;
	}

	function startEdit(it) {
		editId = it.id;
		form = { name: it.name, remark: it.remark };
		showForm = true;
	}

	async function save() {
		saving = true;
		error = '';
		try {
			const body = JSON.stringify({ ...form, name: form.name.trim() });
			if (editId) await api(`/api/${kind}/${editId}`, { method: 'PUT', body });
			else await api(`/api/${kind}`, { method: 'POST', body });
			showForm = false;
			await load();
		} catch (e) {
			error = e.message;
		} finally {
			saving = false;
		}
	}

	async function remove(it) {
		error = '';
		try {
			await api(`/api/${kind}/${it.id}`, { method: 'DELETE' });
			await load();
		} catch (e) {
			error = e.message;
		}
	}

	load();
</script>

<h1>{title}</h1>

{#if error}<p class="error">{error}</p>{/if}

<div class="toolbar">
	<button class="primary" onclick={startCreate}>新建</button>
</div>

{#if showForm}
	<form class="card" onsubmit={(e) => { e.preventDefault(); save(); }}>
		<h2>{editId ? `编辑 #${editId}` : '新建'}</h2>
		<label>名称 *<input bind:value={form.name} required /></label>
		<label>备注<input bind:value={form.remark} /></label>
		<div class="actions">
			<button type="button" onclick={() => (showForm = false)}>取消</button>
			<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
		</div>
	</form>
{/if}

{#if list.length}
	<table>
		<thead>
			<tr><th>名称</th><th>备注</th><th></th></tr>
		</thead>
		<tbody>
			{#each list as it (it.id)}
				<tr>
					<td>{it.name}</td>
					<td>{it.remark || '-'}</td>
					<td class="ops">
						<button onclick={() => startEdit(it)}>编辑</button>
						<button onclick={() => remove(it)}>删除</button>
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
{:else}
	<p class="muted">暂无数据，点击"新建"添加</p>
{/if}

<style>
	h1 { font-size: 1.4rem; }
	.toolbar { margin-bottom: 1rem; }
	.card { background: #fff; border: 1px solid #eee; border-radius: 8px; padding: 1rem; margin-bottom: 1rem; max-width: 420px; }
	.card h2 { font-size: 1rem; margin: 0 0 0.8rem; }
	label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	input { padding: 0.4rem; border: 1px solid #ccc; border-radius: 4px; }
	input:focus { outline: none; border-color: #1677ff; }
	.actions { display: flex; gap: 0.5rem; justify-content: flex-end; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	table { border-collapse: collapse; width: 100%; max-width: 640px; }
	th, td { border-bottom: 1px solid #ddd; padding: 0.4rem 0.6rem; text-align: left; }
	.ops { white-space: nowrap; }
	.muted { color: #888; }
	.error { color: #c0392b; }
</style>
<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';

	let list = $state([]);
	let filterType = $state('');
	let error = $state('');
	let showForm = $state(false);
	let editId = $state(0);
	let saving = $state(false);
	let form = $state({ name: '', alias: '' });

	async function load() {
		try {
			list = await api('/api/units');
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else error = e.message;
		}
	}

	function startCreate() {
		editId = 0;
		form = { name: '', alias: '' };
		showForm = true;
	}

	function startEdit(u) {
		editId = u.id;
		form = { name: u.name, alias: u.alias };
		showForm = true;
	}

	async function save() {
		saving = true;
		error = '';
		try {
			const body = JSON.stringify({ ...form, name: form.name.trim() });
			if (editId) await api(`/api/units/${editId}`, { method: 'PUT', body });
			else await api('/api/units', { method: 'POST', body });
			showForm = false;
			await load();
		} catch (e) {
			error = e.message;
		} finally {
			saving = false;
		}
	}

	async function remove(u) {
		error = '';
		try {
			await api(`/api/units/${u.id}`, { method: 'DELETE' });
			await load();
		} catch (e) {
			error = e.message;
		}
	}

	load();
</script>

<h1>单位维护</h1>

{#if error}<p class="error">{error}</p>{/if}

<div class="toolbar">
	<label class="inline">
		类型
		<select bind:value={filterType} onchange={load}>
			<option value="">全部</option>
			<option value="weight">计重</option>
			<option value="count">计数</option>
		</select>
	</label>
	<button class="primary" onclick={startCreate}>新增计数单位</button>
</div>

{#if showForm}
	<form class="card" onsubmit={(e) => { e.preventDefault(); save(); }}>
		<h2>{editId ? `编辑计数单位 #${editId}` : '新增计数单位'}</h2>
		<label>名称 *<input bind:value={form.name} required /></label>
		<label>别名<input bind:value={form.alias} /></label>
		<div class="actions">
			<button type="button" onclick={() => (showForm = false)}>取消</button>
			<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
		</div>
	</form>
{/if}

<div class="table-card">
	<table>
		<thead>
			<tr><th>名称</th><th>类型</th><th>来源</th><th>别名</th><th>操作</th></tr>
		</thead>
		<tbody>
			{#each list as u (u.id)}
				<tr>
					<td>{u.name}</td>
					<td>{u.unit_type === 'weight' ? '计重' : '计数'}</td>
					<td>
						{#if u.source === 'system'}<span class="tag system">系统内置</span>
						{:else}<span class="tag">手动建立</span>{/if}
					</td>
					<td>{u.alias || '-'}</td>
					<td class="ops">
						{#if u.source === 'system'}
							<span class="muted">不可修改</span>
						{:else}
							<button onclick={() => startEdit(u)}>编辑</button>
							<button class="danger" onclick={() => remove(u)}>删除</button>
						{/if}
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
</div>

<style>
	h1 { font-size: 1.4rem; }
	.toolbar { display: flex; gap: 0.8rem; align-items: center; margin-bottom: 1rem; }
	label.inline { display: flex; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #666; }
	.card { background: #fff; border: 1px solid #eee; border-radius: 8px; padding: 1rem; margin-bottom: 1rem; max-width: 560px; }
	.card h2 { font-size: 1rem; margin: 0 0 0.8rem; }
	label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	input, select { padding: 0.4rem; border: 1px solid #ccc; border-radius: 4px; }
	input:focus, select:focus { outline: none; border-color: #1677ff; }
	.actions { display: flex; gap: 0.5rem; justify-content: flex-end; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	table { border-collapse: separate; border-spacing: 0; width: 100%; }
	.table-card { background: #fff; border-radius: 8px; box-shadow: 0 1px 4px rgb(0 0 0 / 0.06); overflow: hidden; }
	th { background: #f5f7fa; color: #666; font-size: 0.85rem; font-weight: 600; text-align: left; padding: 0.65rem 0.9rem; }
	td { padding: 0.65rem 0.9rem; border-bottom: 1px solid #f0f0f0; font-size: 0.9rem; }
	tbody tr:last-child td { border-bottom: none; }
	tbody tr:hover td { background: #f5f9ff; }
	.ops { white-space: nowrap; }
	.ops button { padding: 0.25rem 0.7rem; font-size: 0.85rem; background: #fff; border: 1px solid #d9d9d9; border-radius: 4px; color: #1677ff; cursor: pointer; }
	.ops button.danger { color: #c0392b; }
	.ops button:hover { border-color: currentColor; }
	.tag { padding: 0.1rem 0.5rem; border-radius: 3px; background: #f0f0f0; font-size: 0.8rem; }
	.tag.system { background: #e6f4ff; color: #1677ff; }
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #c0392b; }
</style>
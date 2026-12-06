<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';

	let list = $state([]);
	let weightUnits = $state([]);
	let filterType = $state('');
	let error = $state('');
	let showForm = $state(false);
	let editId = $state(0);
	let saving = $state(false);
	let form = $state({ name: '', remark: '' });

	// 换算器
	let convFrom = $state('kg');
	let convTo = $state('g');
	let convQty = $state(1);
	let convResult = $state('');

	async function load() {
		try {
			list = await api('/api/units');
			weightUnits = list.filter((u) => u.unit_type === 'weight');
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

	function startEdit(u) {
		editId = u.id;
		form = { name: u.name, remark: u.remark };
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

	async function convert() {
		convResult = '';
		error = '';
		try {
			const r = await api(
				`/api/units/convert?from=${encodeURIComponent(convFrom)}&to=${encodeURIComponent(convTo)}&qty=${convQty}`
			);
			convResult = `${r.qty} ${r.from} = ${r.result} ${r.to}`;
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

<section class="conv card">
	<h2>计重单位换算（系统内置换算表）</h2>
	<div class="conv-row">
		<input type="number" min="0" bind:value={convQty} style="width: 7rem" />
		<select bind:value={convFrom}>
			{#each weightUnits as u (u.id)}<option value={u.name}>{u.name}</option>{/each}
		</select>
		<span>=</span>
		<select bind:value={convTo}>
			{#each weightUnits as u (u.id)}<option value={u.name}>{u.name}</option>{/each}
		</select>
		<button onclick={convert}>换算</button>
		{#if convResult}<strong>{convResult}</strong>{/if}
	</div>
</section>

{#if showForm}
	<form class="card" onsubmit={(e) => { e.preventDefault(); save(); }}>
		<h2>{editId ? `编辑计数单位 #${editId}` : '新增计数单位'}</h2>
		<label>名称 *<input bind:value={form.name} required /></label>
		<label>备注<input bind:value={form.remark} /></label>
		<div class="actions">
			<button type="button" onclick={() => (showForm = false)}>取消</button>
			<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
		</div>
	</form>
{/if}

<table>
	<thead>
		<tr><th>名称</th><th>类型</th><th>换算率（基准 g）</th><th>来源</th><th>备注</th><th></th></tr>
	</thead>
	<tbody>
		{#each list as u (u.id)}
			<tr>
				<td>{u.name}</td>
				<td>{u.unit_type === 'weight' ? '计重' : '计数'}</td>
				<td>{u.unit_type === 'weight' ? u.base_rate : '-'}</td>
				<td>
					{#if u.source === 'system'}<span class="tag system">系统内置</span>
					{:else}<span class="tag">自定义</span>{/if}
				</td>
				<td>{u.remark || '-'}</td>
				<td class="ops">
					{#if u.source === 'system'}
						<span class="muted">不可修改</span>
					{:else}
						<button onclick={() => startEdit(u)}>编辑</button>
						<button onclick={() => remove(u)}>删除</button>
					{/if}
				</td>
			</tr>
		{/each}
	</tbody>
</table>

<style>
	h1 { font-size: 1.4rem; }
	.toolbar { display: flex; gap: 0.8rem; align-items: center; margin-bottom: 1rem; }
	label.inline { display: flex; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #666; }
	.card { background: #fff; border: 1px solid #eee; border-radius: 8px; padding: 1rem; margin-bottom: 1rem; max-width: 560px; }
	.card h2 { font-size: 1rem; margin: 0 0 0.8rem; }
	.conv-row { display: flex; gap: 0.5rem; align-items: center; flex-wrap: wrap; }
	label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.6rem; }
	input, select { padding: 0.4rem; border: 1px solid #ccc; border-radius: 4px; }
	input:focus, select:focus { outline: none; border-color: #1677ff; }
	.actions { display: flex; gap: 0.5rem; justify-content: flex-end; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	table { border-collapse: collapse; width: 100%; }
	th, td { border-bottom: 1px solid #ddd; padding: 0.4rem 0.6rem; text-align: left; }
	.ops { white-space: nowrap; }
	.tag { padding: 0.1rem 0.5rem; border-radius: 3px; background: #f0f0f0; font-size: 0.8rem; }
	.tag.system { background: #e6f4ff; color: #1677ff; }
	.muted { color: #999; font-size: 0.85rem; }
	.error { color: #c0392b; }
</style>
<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';

	let list = $state([]);
	let types = $state([]);
	let filterType = $state('');
	let error = $state('');
	let showForm = $state(false);
	let editId = $state(0);
	let saving = $state(false);

	function emptyForm() {
		return { dict_type: '', code: '', label: '', sort_order: 0, remark: '' };
	}
	let form = $state(emptyForm());

	async function load() {
		try {
			types = await api('/api/dicts/types');
			const qs = filterType ? `?type=${encodeURIComponent(filterType)}` : '';
			list = await api(`/api/dicts${qs}`);
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else error = e.message;
		}
	}

	function startCreate() {
		editId = 0;
		form = emptyForm();
		form.dict_type = filterType || '';
		showForm = true;
	}

	function startEdit(d) {
		editId = d.id;
		form = {
			dict_type: d.dict_type,
			code: d.code,
			label: d.label,
			sort_order: d.sort_order,
			remark: d.remark
		};
		showForm = true;
	}

	async function save() {
		saving = true;
		error = '';
		try {
			const body = JSON.stringify(form);
			if (editId) await api(`/api/dicts/${editId}`, { method: 'PUT', body });
			else await api('/api/dicts', { method: 'POST', body });
			showForm = false;
			await load();
		} catch (e) {
			error = e.message;
		} finally {
			saving = false;
		}
	}

	async function remove(d) {
		error = '';
		try {
			await api(`/api/dicts/${d.id}`, { method: 'DELETE' });
			await load();
		} catch (e) {
			error = e.message;
		}
	}

	load();
</script>

<h1>数据字典</h1>

{#if error}<p class="error">{error}</p>{/if}

<div class="toolbar">
	<label class="inline">
		类型筛选
		<select bind:value={filterType} onchange={load}>
			<option value="">全部</option>
			{#each types as t (t)}
				<option value={t}>{t}</option>
			{/each}
		</select>
	</label>
	<button class="primary" onclick={startCreate}>新建字典项</button>
</div>

{#if showForm}
	<form class="card" onsubmit={(e) => { e.preventDefault(); save(); }}>
		<h2>{editId ? `编辑字典项 #${editId}` : '新建字典项'}</h2>
		<div class="grid">
			<label>字典类型 *<input bind:value={form.dict_type} required placeholder="如 unit / category" /></label>
			<label>编码 *<input bind:value={form.code} required /></label>
			<label>名称 *<input bind:value={form.label} required /></label>
			<label>排序<input bind:value={form.sort_order} type="number" /></label>
		</div>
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
			<tr><th>类型</th><th>编码</th><th>名称</th><th>排序</th><th>备注</th><th></th></tr>
		</thead>
		<tbody>
			{#each list as d (d.id)}
				<tr>
					<td>{d.dict_type}</td>
					<td>{d.code}</td>
					<td>{d.label}</td>
					<td>{d.sort_order}</td>
					<td>{d.remark || '-'}</td>
					<td class="ops">
						<button onclick={() => startEdit(d)}>编辑</button>
						<button onclick={() => remove(d)}>删除</button>
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
{:else}
	<p class="muted">暂无字典项。可用类型如 unit（单位）、category（商品分类）等，自由定义。</p>
{/if}

<style>
	h1 { font-size: 1.4rem; }
	.toolbar { display: flex; gap: 0.8rem; align-items: center; margin-bottom: 1rem; }
	label.inline { display: flex; align-items: center; gap: 0.4rem; font-size: 0.85rem; color: #666; }
	.card { background: #fff; border: 1px solid #eee; border-radius: 8px; padding: 1rem; margin-bottom: 1rem; }
	.card h2 { font-size: 1rem; margin: 0 0 0.8rem; }
	.grid { display: grid; grid-template-columns: repeat(4, 1fr); gap: 0.6rem; margin-bottom: 0.6rem; }
	label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; }
	input, select { padding: 0.4rem; border: 1px solid #ccc; border-radius: 4px; font: inherit; color: #333; }
	input:focus, select:focus { outline: none; border-color: #1677ff; }
	.actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.6rem; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	table { border-collapse: collapse; width: 100%; }
	th, td { border-bottom: 1px solid #ddd; padding: 0.4rem 0.6rem; text-align: left; }
	.ops { white-space: nowrap; }
	.muted { color: #888; }
	.error { color: #c0392b; }
</style>
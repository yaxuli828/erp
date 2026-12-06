<script>
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';

	let list = $state([]);
	let q = $state('');
	let error = $state('');
	let showForm = $state(false);
	let editId = $state(0);
	let saving = $state(false);

	function emptyForm() {
		return {
			code: '',
			name: '',
			unit: '',
			spec: '',
			category: '',
			purchase_price: 0,
			sale_price: 0,
			status: 'active',
			remark: ''
		};
	}
	let form = $state(emptyForm());

	async function load() {
		try {
			const qs = q.trim() ? `?q=${encodeURIComponent(q.trim())}` : '';
			list = await api(`/api/products${qs}`);
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else error = e.message;
		}
	}

	function startCreate() {
		editId = 0;
		form = emptyForm();
		showForm = true;
	}

	function startEdit(p) {
		editId = p.id;
		form = {
			code: p.code,
			name: p.name,
			unit: p.unit,
			spec: p.spec,
			category: p.category,
			purchase_price: p.purchase_price,
			sale_price: p.sale_price,
			status: p.status,
			remark: p.remark ?? ''
		};
		showForm = true;
	}

	async function save() {
		saving = true;
		error = '';
		try {
			const body = JSON.stringify({ ...form, code: form.code.trim(), name: form.name.trim() });
			if (editId) await api(`/api/products/${editId}`, { method: 'PUT', body });
			else await api('/api/products', { method: 'POST', body });
			showForm = false;
			await load();
		} catch (e) {
			error = e.message;
		} finally {
			saving = false;
		}
	}

	async function remove(p) {
		error = '';
		try {
			await api(`/api/products/${p.id}`, { method: 'DELETE' });
			await load();
		} catch (e) {
			error = e.message;
		}
	}

	load();
</script>

<h1>商品主数据</h1>

{#if error}<p class="error">{error}</p>{/if}

<div class="toolbar">
	<input placeholder="搜索编码/名称" bind:value={q} onkeydown={(e) => e.key === 'Enter' && load()} />
	<button onclick={load}>搜索</button>
	<button class="primary" onclick={startCreate}>新建商品</button>
</div>

{#if showForm}
	<form class="card" onsubmit={(e) => { e.preventDefault(); save(); }}>
		<h2>{editId ? `编辑商品 #${editId}` : '新建商品'}</h2>
		<div class="grid">
			<label>编码 *<input bind:value={form.code} required /></label>
			<label>名称 *<input bind:value={form.name} required /></label>
			<label>单位<input bind:value={form.unit} /></label>
			<label>规格<input bind:value={form.spec} /></label>
			<label>分类<input bind:value={form.category} /></label>
			<label>进价<input bind:value={form.purchase_price} type="number" step="0.01" min="0" /></label>
			<label>售价<input bind:value={form.sale_price} type="number" step="0.01" min="0" /></label>
			<label>
				状态
				<select bind:value={form.status}>
					<option value="active">启用</option>
					<option value="inactive">停用</option>
				</select>
			</label>
		</div>
		<label>备注<textarea bind:value={form.remark} rows="2"></textarea></label>
		<div class="actions">
			<button type="button" onclick={() => (showForm = false)}>取消</button>
			<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
		</div>
	</form>
{/if}

{#if list.length}
	<table>
		<thead>
			<tr>
				<th>编码</th><th>名称</th><th>单位</th><th>分类</th>
				<th>进价</th><th>售价</th><th>状态</th><th></th>
			</tr>
		</thead>
		<tbody>
			{#each list as p (p.id)}
				<tr>
					<td>{p.code}</td>
					<td>{p.name}</td>
					<td>{p.unit || '-'}</td>
					<td>{p.category || '-'}</td>
					<td>{p.purchase_price}</td>
					<td>{p.sale_price}</td>
					<td>{p.status === 'active' ? '启用' : '停用'}</td>
					<td class="ops">
						<button onclick={() => startEdit(p)}>编辑</button>
						<button onclick={() => remove(p)}>删除</button>
					</td>
				</tr>
			{/each}
		</tbody>
	</table>
{:else}
	<p class="muted">暂无商品，点击"新建商品"添加</p>
{/if}

<style>
	h1 { font-size: 1.4rem; }
	.toolbar { display: flex; gap: 0.5rem; margin-bottom: 1rem; }
	.toolbar input { flex: 1; max-width: 260px; }
	.card { background: #fff; border: 1px solid #eee; border-radius: 8px; padding: 1rem; margin-bottom: 1rem; }
	.card h2 { font-size: 1rem; margin: 0 0 0.8rem; }
	.grid { display: grid; grid-template-columns: repeat(4, 1fr); gap: 0.6rem; margin-bottom: 0.6rem; }
	label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; }
	input, select, textarea { padding: 0.4rem; border: 1px solid #ccc; border-radius: 4px; font: inherit; color: #333; }
	input:focus, select:focus, textarea:focus { outline: none; border-color: #1677ff; }
	.actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.6rem; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	table { border-collapse: collapse; width: 100%; }
	th, td { border-bottom: 1px solid #ddd; padding: 0.4rem 0.6rem; text-align: left; }
	.ops { white-space: nowrap; }
	.muted { color: #888; }
	.error { color: #c0392b; }
	@media (max-width: 720px) { .grid { grid-template-columns: repeat(2, 1fr); } }
</style>
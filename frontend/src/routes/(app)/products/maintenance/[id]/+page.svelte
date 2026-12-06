<script>
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api } from '$lib/api';
	import { session } from '$lib/session.svelte.js';
	import Combobox from '$lib/Combobox.svelte';

	const id = $derived(Number(page.params.id));

	let prod = $state(null);
	let cats = $state([]);
	let units = $state([]);
	let error = $state('');
	let toast = $state('');
	let toastTimer = null;
	let saving = $state(false);
	let form = $state({ name: '', category_id: 0, unit: '', spec: '', barcode: '' });

	const tree = $derived([...cats].sort((a, b) => a.level - b.level || a.id - b.id));
	const catItems = $derived(
		tree.map((c) => ({ value: c.id, label: '　'.repeat(c.level - 1) + c.name, text: c.name }))
	);
	const unitItems = $derived(
		units
			.filter((u) => u.unit_type === (prod?.product_type === 'weight' ? 'weight' : 'count'))
			.map((u) => ({ value: u.name, label: u.name }))
	);

	function showToast(msg) {
		toast = msg;
		if (toastTimer) clearTimeout(toastTimer);
		toastTimer = setTimeout(() => (toast = ''), 2500);
	}

	async function load() {
		try {
			[prod, cats, units] = await Promise.all([
				api(`/api/products/${id}`),
				api('/api/categories'),
				api('/api/units').catch(() => [])
			]);
			form = {
				name: prod.name,
				category_id: prod.category_id,
				unit: prod.unit || '',
				spec: prod.spec || '',
				barcode: prod.barcode || ''
			};
		} catch (e) {
			if (e.status === 401) await goto('/login');
			else error = e.message;
		}
	}

	async function save() {
		if (!form.name.trim()) {
			showToast('商品名称不能为空');
			return;
		}
		if (!form.category_id) {
			showToast('请选择分类');
			return;
		}
		saving = true;
		try {
			await api(`/api/products/${id}`, {
				method: 'PUT',
				body: JSON.stringify(form)
			});
			showToast('商品已保存');
			setTimeout(() => goto('/products/maintenance'), 400);
		} catch (e) {
			showToast(e.message);
		} finally {
			saving = false;
		}
	}

	load();
</script>

{#if !session.can('btn:maintenance:update')}
	<h1>商品编辑</h1>
	<p class="error">没有编辑商品的权限</p>
{:else if !prod}
	<h1>商品编辑</h1>
	{#if error}<p class="error">{error}</p>{:else}<p class="muted">加载中…</p>{/if}
{:else}
	{#if toast}<div class="toast" role="alert">{toast}</div>{/if}
	<div class="bar">
		<button type="button" onclick={() => goto('/products/maintenance')}>← 返回列表</button>
		<h1>商品编辑 <span class="muted">{prod.code}</span></h1>
	</div>

	<div class="card">
		<form onsubmit={(e) => { e.preventDefault(); save(); }}>
			<label>商品编码<input value={prod.code} disabled /></label>
			<label>商品类型
				<span class="tag {prod.product_type === 'weight' ? 'tag-w' : 'tag-c'}">
					{prod.product_type === 'weight' ? '计重' : '计数'}（创建后不可改）
				</span>
			</label>
			<label>商品名称 *<input bind:value={form.name} autocomplete="off" /></label>
			<label>所属分类 *
				<Combobox items={catItems} bind:value={form.category_id} placeholder="搜索并选择分类" />
			</label>
			<label>计量单位
				<Combobox items={unitItems} bind:value={form.unit} placeholder="搜索并选择单位" />
			</label>
			<label>规格<input bind:value={form.spec} /></label>
			<label>条码<input bind:value={form.barcode} /></label>
			<div class="actions">
				<button type="button" onclick={() => goto('/products/maintenance')}>取消</button>
				<button type="submit" class="primary" disabled={saving}>{saving ? '保存中…' : '保存'}</button>
			</div>
		</form>
	</div>
{/if}

<style>
	.bar { display: flex; align-items: center; gap: 0.8rem; margin-bottom: 1rem; }
	h1 { font-size: 1.3rem; margin: 0; }
	.muted { color: #999; font-size: 0.9rem; font-weight: 400; }
	.error { color: #c0392b; }
	.card { background: #fff; border: 1px solid #eef0f3; border-radius: 8px; padding: 1.2rem 1.4rem; max-width: 420px; }
	label { display: flex; flex-direction: column; gap: 0.25rem; font-size: 0.85rem; color: #666; margin-bottom: 0.7rem; }
	input, .cb-input { padding: 0.45rem; border: 1px solid #ccc; border-radius: 4px; }
	input:focus, .cb-input:focus { outline: none; border-color: #1677ff; }
	input:disabled { background: #f5f5f5; color: #999; }
	.tag { display: inline-block; padding: 0.15rem 0.5rem; border-radius: 3px; font-size: 0.8rem; }
	.tag-w { background: #fff7e6; color: #d46b08; }
	.tag-c { background: #e6f4ff; color: #1677ff; }
	.actions { display: flex; gap: 0.5rem; justify-content: flex-end; margin-top: 0.8rem; }
	button { padding: 0.4rem 0.8rem; border: 1px solid #ccc; border-radius: 4px; background: #f5f5f5; cursor: pointer; }
	button.primary { background: #1677ff; border-color: #1677ff; color: #fff; }
	button:disabled { opacity: 0.6; cursor: default; }
	.toast { position: fixed; top: 24px; left: 50%; transform: translateX(-50%); background: rgb(0 0 0 / 0.75); color: #fff; padding: 0.5rem 1.2rem; border-radius: 4px; font-size: 0.9rem; z-index: 100; }
</style>
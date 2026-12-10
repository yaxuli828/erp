<script>
	let error = $state('');
</script>

<h1>仪表盘</h1>

{#if error}<p class="error">{error}</p>{/if}

<style>
	h1 { font-size: 1.4rem; }
	.error { color: #ff4d4f; }
</style>
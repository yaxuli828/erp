import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [sveltekit()],
	server: {
		// 开发时把 /api 代理到 Axum 后端，避免跨域配置
		proxy: {
			'/api': 'http://localhost:8080'
		}
	}
});
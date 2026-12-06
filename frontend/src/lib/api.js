const TOKEN_KEY = 'erp_token';

export function getToken() {
	return typeof localStorage !== 'undefined' ? localStorage.getItem(TOKEN_KEY) : null;
}

export function setToken(token) {
	localStorage.setItem(TOKEN_KEY, token);
}

export function clearToken() {
	localStorage.removeItem(TOKEN_KEY);
}

/**
 * 带鉴权的 fetch 封装：自动附加 Bearer token，
 * 401 时清除令牌并跳转登录页，非 2xx 抛出后端错误信息
 */
export async function api(path, options = {}) {
	const headers = { 'Content-Type': 'application/json', ...(options.headers || {}) };
	const token = getToken();
	if (token) headers.Authorization = `Bearer ${token}`;

	const res = await fetch(path, { ...options, headers });

	if (res.status === 401) {
		clearToken();
		const body = await res.json().catch(() => ({}));
		if (!location.pathname.startsWith('/login')) location.href = '/login';
		const err = new Error(body.error || '登录已过期，请重新登录');
		err.status = 401;
		throw err;
	}
	if (!res.ok) {
		const body = await res.json().catch(() => ({}));
		const err = new Error(body.error || `HTTP ${res.status}`);
		err.status = res.status;
		throw err;
	}
	return res.status === 204 ? null : res.json();
}
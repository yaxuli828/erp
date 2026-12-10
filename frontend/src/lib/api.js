import { goto } from '$app/navigation';
import { session } from './session.svelte.js';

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

// 时间显示格式化：后端返回 "2026-01-02T12:33:45"，列表页统一显示到分钟（2026-01-02 12:33）
export function fmtDT(s) {
	if (!s) return '-';
	return String(s).replace('T', ' ').slice(0, 16);
}

// 401 统一处理：清令牌 + 清会话 + 去抖跳转登录页（并发多个 401 只跳一次）
let redirecting = false;
function handleUnauthorized() {
	clearToken();
	session.clear();
	if (redirecting) return;
	// 已在登录页（如登录失败 401）不再跳转
	if (typeof window !== 'undefined' && window.location.pathname === '/login') return;
	redirecting = true;
	goto('/login').finally(() => {
		redirecting = false;
	});
}

// 请求默认超时（毫秒）：避免请求悬挂导致页面一直转圈
export const API_TIMEOUT_MS = 15000;

/**
 * 带鉴权的 fetch 封装：自动附加 Bearer token，
 * 401 时清除令牌与会话并跳转登录页，非 2xx 抛出后端错误信息。
 * 支持 options.signal（调用方可主动取消）与 options.timeout（覆盖默认超时）。
 */
export async function api(path, options = {}) {
	const headers = { 'Content-Type': 'application/json', ...(options.headers || {}) };
	const token = getToken();
	if (token) headers.Authorization = `Bearer ${token}`;
	const { signal, timeout, ...rest } = options;

	// 调用方传入已中止的 signal：直接拒绝，不再发出请求
	// （addEventListener 对已 aborted 的信号不会触发回调，请求将无法取消）
	if (signal?.aborted) throw signal.reason;

	// 超时与调用方 signal 合并；需区分两种 abort 来源：
	// 超时（本函数定时器触发）报超时文案，调用方主动取消则原样透传其信号/原因
	const ctrl = new AbortController();
	let timedOut = false;
	const timer = setTimeout(() => {
		timedOut = true;
		ctrl.abort();
	}, timeout ?? API_TIMEOUT_MS);
	const onAbort = () => ctrl.abort();
	signal?.addEventListener('abort', onAbort);

	let res;
	try {
		res = await fetch(path, { ...rest, headers, signal: ctrl.signal });
	} catch (e) {
		if (ctrl.signal.aborted) {
			if (timedOut) throw new Error('请求超时，请稍后重试');
			// 调用方主动取消：透传外部信号的中止原因，不报超时
			throw signal?.reason ?? e;
		}
		throw e;
	} finally {
		clearTimeout(timer);
		signal?.removeEventListener('abort', onAbort);
	}

	if (res.status === 401) {
		handleUnauthorized();
		const body = await res.json().catch(() => ({}));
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
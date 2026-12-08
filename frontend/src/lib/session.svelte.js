// 全局会话状态：当前用户 + 权限编码集合，供各页面做菜单/按钮权限门控
import { api } from './api.js';

class Session {
	user = $state(null);
	perms = $state([]);
	is_admin = $state(false);

	setMe(u) {
		this.user = u;
		this.perms = u?.permissions ?? [];
		this.is_admin = !!u?.is_admin;
	}

	clear() {
		this.user = null;
		this.perms = [];
		this.is_admin = false;
	}

	/** 重新拉取 /me 并更新会话（权限在管理端变更后刷新即可生效） */
	async refreshMe() {
		this.setMe(await api('/api/auth/me'));
		return this.user;
	}

	/** 是否拥有某权限（admin 超管拥有全部） */
	can(code) {
		return this.is_admin || this.perms.includes(code);
	}
}

export const session = new Session();
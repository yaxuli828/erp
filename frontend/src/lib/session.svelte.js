// 全局会话状态：当前用户 + 权限编码集合，供各页面做菜单/按钮权限门控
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

	/** 是否拥有某权限（admin 超管拥有全部） */
	can(code) {
		return this.is_admin || this.perms.includes(code);
	}
}

export const session = new Session();
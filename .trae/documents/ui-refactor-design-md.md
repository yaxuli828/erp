# UI 视觉规范统一重构计划

## Context

项目根目录已有 DESIGN.md 设计规范（基于 awesome-design-md Linear 模板校准）。经全量盘点（9 个页面 + 6 个共享组件），整体一致性较好：DataTable/Combobox/CategoryTreeSelect/ImportModal 及列表页按钮/输入框/弹窗/Toast/标签均已符合规范。剩余少量偏差需统一，用户已确认两项决策：**删除红统一 #ff4d4f**、**计重标签改蓝底**。

## 改动清单

### 1. DESIGN.md 校准（文档跟代码对齐，2 处）
- `sidebar*` token 改名为 `nav*`（实际是顶部导航 #001529，不是侧边栏），正文措辞同步
- 遮罩透明度：文档写 0.45，全站实际统一 0.35 → 文档改 0.35

### 2. 删除红统一 #ff4d4f（约 14 处，替换旧值 #c0392b / #d4380d / #cf1322）
- `frontend/src/lib/DataTable.svelte`（操作列删除）
- `frontend/src/lib/ProductPickerModal.svelte`
- `(app)/products/maintenance/+page.svelte`（删除商品等）
- `(app)/products/categories/+page.svelte`
- `(app)/products/batch-templates/+page.svelte`
- `(app)/users/+page.svelte`、`(app)/roles/+page.svelte`、`(app)/products/units/+page.svelte`
- `(app)/+page.svelte`（error 色）

### 3. ProductPickerModal 内嵌表格对齐列表规范
- `plist` 字号 0.9rem → 13px；th 底色 #fafafa → #f5f7fa；单元格 padding 0.4rem 0.6rem → 0.58rem 0.9rem；面板边框 #e8e8e8 → #e5e6eb

### 4. maintenance 单位换算表对齐表头规范
- conv-table th：#fafafa → #f5f7fa，0.8rem → 13px

### 5. 计重标签改蓝底 + 标签 padding 对齐
- maintenance 列表「计重」标签 #fff7e6/#d46b08 → #e6f4ff/#1677ff；标签 padding 0.05rem 0.45rem → 0.1rem 0.5rem

### 6. login 页对齐
- 卡片阴影 `0 2px 12px .08` → `0 1px 4px rgba(0,0,0,0.06)`；label 色 #999 → #666

## 验证

1. `npx vite build`（PATH 加 $HOME/.local/node-v26.14.0-darwin-arm64/bin）
2. 浏览器逐页检查：/products/maintenance（计重蓝标签、删除红、换算表头）、/products/categories、/products/units、/products/batch-templates、/users、/roles、登录页、商品选择器弹窗内表格
3. git 提交（中文提交信息）

## 不做

- 不改布局结构、不引入新组件、不改交互逻辑；纯样式数值统一
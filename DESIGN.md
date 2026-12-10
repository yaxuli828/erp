---
version: 1
name: ERP-design-system
description: "基于 awesome-design-md 的 Linear 模板，按本项目现状校准的轻量设计系统。ERP 是内部后台管理系统：亮色画布 + 深蓝顶部导航 + Ant Design 蓝主色，信息密度优先。列表/表格文字 13px、行高紧凑、弹窗表单两列网格。本文档供 AI agent 生成 UI 时遵循，数值与现有代码实测一致，冲突时以现有代码为准。"

colors:
  primary: "#1677ff"
  primary-hover: "#4096ff"
  on-primary: "#ffffff"
  nav: "#001529"
  nav-dropdown: "#002140"
  nav-text: "rgba(255,255,255,0.7)"
  canvas: "#f0f2f5"
  surface: "#ffffff"
  surface-muted: "#f5f5f5"
  surface-th: "#f5f7fa"
  ink: "#333333"
  ink-strong: "#1a1a1a"
  ink-muted: "#666666"
  ink-subtle: "#999999"
  hairline: "#d9d9d9"
  hairline-light: "#f0f0f0"
  border-input: "#cccccc"
  tag-neutral-bg: "#f0f0f0"
  tag-weight-bg: "#e6f4ff"
  tag-weight-fg: "#1677ff"
  tag-count-bg: "#f6ffed"
  tag-count-fg: "#52c41a"
  link-danger: "#ff4d4f"
  focus-bg: "#f0f7ff"
  menu-active-bg: "rgba(255,255,255,0.1)"

typography:
  font-family: "system-ui, -apple-system, sans-serif"
  list:
    fontSize: 13px
    lineHeight: 1.4
    use: "DataTable 表头、单元格、操作按钮、标签（全部列表页统一）"
  body:
    fontSize: 14px
    lineHeight: 1.5
    use: "表单标签、按钮、正文默认"
  body-sm:
    fontSize: 12px
    use: "辅助说明、计数角标"
  heading:
    fontSize: 16px
    fontWeight: 600
    use: "面板标题、弹窗标题"

rounded:
  xs: 3px   # 小标签
  sm: 4px   # 按钮、输入框、下拉菜单（主流值）
  md: 6px   # 树节点、内嵌面板
  lg: 8px   # 卡片（table-card）、弹窗（modal）

spacing:
  xxs: 4px
  xs: 8px
  sm: 12px
  md: 16px
  lg: 24px

components:
  table-card:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.lg}"
    boxShadow: "0 1px 4px rgba(0,0,0,0.06)"
    use: "所有列表页表格容器（DataTable）"
  table-th:
    backgroundColor: "{colors.surface-th}"
    textColor: "{colors.ink-muted}"
    typography: "{typography.list}"
    fontWeight: 600
    padding: "0.4rem 0.9rem"
  table-td:
    textColor: "{colors.ink}"
    typography: "{typography.list}"
    rowHeight: "32px 统一固定行高（内容垂直居中，含 1px 底边框）"
    padding: "0 0.9rem"
    border: "1px solid {colors.hairline-light}"
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.sm}"
    padding: "0.4rem 0.8rem"
  button-secondary:
    backgroundColor: "{colors.surface-muted}"
    borderColor: "{colors.border-input}"
    textColor: "{colors.ink}"
    rounded: "{rounded.sm}"
    padding: "0.4rem 0.8rem"
  button-ghost:
    backgroundColor: "transparent"
    borderColor: "{colors.primary}"
    textColor: "{colors.primary}"
    rounded: "{rounded.sm}"
    use: "操作列按钮、模板下载等次要动作"
  text-input:
    backgroundColor: "{colors.surface}"
    borderColor: "{colors.border-input}"
    rounded: "{rounded.sm}"
    padding: "0.45rem"
  text-input-focused:
    borderColor: "{colors.primary}"
    outline: none
  tag:
    rounded: "{rounded.xs}"
    typography: "{typography.list}"
    padding: "0.1rem 0.5rem"
  modal:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.lg}"
    padding: "1.2rem 1.4rem"
    boxShadow: "0 4px 20px rgba(0,0,0,0.18)"
    widths: "普通 320-380px；多列表单/宽表格弹窗 760px（max-width 92-94vw）"
  toast:
    backgroundColor: "rgba(0,0,0,0.75)"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.sm}"
    position: "弹窗顶部居中，2.5s 自动消失"
  pager:
    alignment: "右对齐（flex-end），位于列表卡片下方"
    typography: "{typography.list}"
    controls: "每页显示下拉 + 共 N 条 + 上一页/下一页 + 第 x / y 页"
    pageSizes: "200 / 400 / 800 / 1000，默认 200（全站统一）"
    component: "$lib/Pager.svelte（所有列表页复用）"
---

## 定位

本项目是内部 ERP 后台管理系统（SvelteKit + Ant Design 蓝风格），不是营销站。设计目标：**信息密度优先、一致、可扫描**。所有页面走同一套：顶部深蓝导航 + 亮色内容区 + 白卡片表格。

来源说明：结构与组件 token 化方式取自 VoltAgent/awesome-design-md 的 Linear 模板；色板、字号、间距按本项目现有代码实测校准（Linear 原模板为暗色营销站，仅取「单一主色稀缺使用、层级靠表面阶梯、hairline 细线」三条原则）。

## 颜色

### 品牌与强调
- **Ant Design 蓝** `{colors.primary}` (#1677ff)：唯一主色。只用于主按钮、链接、焦点边框、选中态。禁止用作大面积背景。
- **悬浮蓝** `{colors.primary-hover}` (#4096ff)：hover 态。
- 禁止引入第二种彩色强调（橙/粉/紫等做装饰）。语义色仅在标签/状态中使用。

### 表面阶梯
- **顶部导航** `{colors.nav}` (#001529)：深蓝固定导航，文字 `{colors.nav-text}`，hover/active 用 `{colors.menu-active-bg}`，下拉菜单 `{colors.nav-dropdown}`。
- **画布** `{colors.canvas}` (#f0f2f5)：内容区背景。
- **表面** `{colors.surface}` (#fff)：卡片、弹窗、表格。层级靠细线与轻阴影，不靠重投影。
- **弱表面** `{colors.surface-muted}` (#f5f5f5)：次按钮底色；`{colors.surface-th}` (#f5f7fa)：表头底色。

### 文字
- 主文字 `{colors.ink}` (#333)；强调 #1a1a1a；次要 `{colors.ink-muted}` (#666)；弱化 `{colors.ink-subtle}` (#999)。
- 删除类动作红 #ff4d4f。
- **时间显示**：列表页建立/修改时间一律显示到分钟（`2026-01-02 12:33`，不带秒），统一用 `$lib/api.js` 的 `fmtDT()`；列宽按 16 字符内容分配，不浪费空间。

### 标签色（列表页状态标签）
- 中性（角色/是/否）：bg `#f0f0f0` + 文字 #666。
- 计重类型：bg `#e6f4ff` + 文字 `{colors.primary}`。
- 计数类型：bg `#f6ffed` + 文字 #52c41a。
- 「是/否」都用同一种中性标签，不要一个用标签一个用纯文本。

## 字体

- 全局 `system-ui, -apple-system, sans-serif`，不引入 webfont。
- **列表 13px 铁律**：所有 DataTable 表头、单元格、操作按钮、状态标签一律 13px，行高紧凑。
- 表单标签、按钮 14px；辅助说明 12px；面板/弹窗标题 16px/600。

## 布局

- 主内容区 padding 1.5rem，顶部为固定导航（高度 48px，内容区 padding-top 预留）。
- 间距以 4px 为基数：4 / 8 / 12 / 16 / 24。
- 表单：单列表单默认；字段多的弹窗用两列 grid（名称|分类、基本单位|规格、品牌|主条码），附加类入口全宽或行内右对齐。
- 表格列宽用百分比固定（DataTable fixed 模式），切换数据时列宽不抖动。

## 形状与阴影

| 场景 | 值 |
|---|---|
| 小标签 | 3px |
| 按钮/输入框/下拉 | 4px |
| 卡片/弹窗 | 8px |
| 卡片阴影 | 0 1px 4px rgba(0,0,0,0.06) |
| 弹窗阴影 | 0 4px 20px rgba(0,0,0,0.18) |
| 分隔线 | 1px solid #f0f0f0（表内）/ #d9d9d9（控件边框） |

不做毛玻璃、不做渐变装饰、不用重阴影。

## 组件规范

### 列表页（DataTable）
- 容器 table-card：白底 8px 圆角轻阴影。
- 表头：#f5f7fa 底、#666 字、13px/600、padding 0.4rem 0.9rem。
- 单元格：13px、#333 字、下边框 #f0f0f0、统一固定行高 32px（内容垂直居中）；斑马纹与底部占位行按行高自动跟随。
- 操作列：白底 #d9d9d9 边框 4px 圆角、蓝字 #1677ff；删除红色。
- 空态：#999 文字居中。

### 按钮
- 主按钮：#1677ff 底白字；次按钮：#f5f5f5 底 #ccc 边框；幽灵按钮：透明底 + #1677ff 边框蓝字。
- 弹窗按钮区右对齐，主按钮在右。

### 表单与弹窗
- 输入框 4px 圆角、#ccc 边框，focus 时边框变 #1677ff、无 outline。
- 分页每页条数等选择器：**禁用原生 `<select>`**——原生弹层由浏览器/系统绘制，跟随系统深色模式出现黑底，与浅色规范冲突；统一用自定义下拉（触发器白底小边框 + 向上弹出的白底菜单，规格同「下拉」一节），见 `$lib/Pager.svelte`。
- 弹窗 8px 圆角、白底、遮罩 rgba(0,0,0,0.35)；宽弹窗 760px + max-height 88vh 内滚。
- 弹窗内多字段两列网格；标签行右端可浮动放置开关类控件（绝对定位，不挤压字段对齐）。
- Toast：黑底白字圆角，弹窗顶部居中，2.5s 自动消失。

### 下拉（Combobox/树选择）
- 菜单白底 #e5e6eb 边框、轻阴影、4px 圆角；hover/选中 #f2f6ff 底蓝字。
- 触发框 hover/focus/open 边框变 #1677ff。

### 分页（Pager）

- 所有列表页底部统一放 `$lib/Pager.svelte`，**右对齐**（flex-end），13px。
- 控件从左到右：每页显示下拉、共 N 条、上一页、第 x / y 页、下一页；按钮 4px 圆角 #d9d9d9 边框白底，禁用半透明。
- 每页条目数选项统一 200 / 400 / 800 / 1000，默认 200。
- 序号列跨页连续（indexOffset）；切换分类/搜索重置回第 1 页；数据变短自动钳制页码。
- 标签类列（如类型/是/否）：DataTable 列配置加 `center: true`，表头与单元格同步水平居中。
- 列宽按单元格内容实测分配：编码/条码等定长内容显示齐全不截断，人名列够四字中文，时间列按 16 字符（到分钟）分配。

## 领域语义：商品条码与多单位

- **主条码 = 基本单位的条码**：`products.unit` 是商品的基本单位（计量/定价/库存锚点），`product_barcodes.is_primary = 1` 那条就是基本单位的主条码。例：可口可乐 330ml 基本单位建「听」，主条码即单听的条码；采购按「箱」（1 箱 = 24 听）走换算链，箱只是 `product_units` 里的目标单位，不改变主条码归属。
- **附加条码 = 一品多码**：`is_primary = 0` 的条码是同一商品、同一基本单位下因不同厂家/批次印刷的不同合法条码（零售行业一物多码），扫到任何一条都识别为同一商品。**不是**上级包装（箱/条）的条码。
- **表结构口径**（勿改语义）：
  - `products`：`unit`（基本单位）、`multi_unit`（是否开启多单位）、无 barcode 列（已迁出）；
  - `product_barcodes`：`(product_id, barcode, is_primary)`，`barcode` 全局唯一（`uq_products_barcode`），条码不关联单位；
  - `product_units`：转换链 `(product_id, sort_order, from_unit, to_unit, qty/gross/tare/net)`，首级 `from_unit` 恒为基本单位，与条码表相互独立。
- 搜索/扫码命中：名称、规格、**任意条码**（主+附加）模糊匹配同一商品（`/api/products?q=`）。

## Do / Don't

**Do**
- 新页面直接复用 DataTable、Pager、Combobox、CategoryTreeSelect、ImportModal 等 $lib 组件。
- 新样式先查本文档 token；拿不准时抄同类型页面的现有写法。
- 保持单一主色：#1677ff 只出现在主 CTA、链接、焦点、选中。
- 列表信息密度优先：13px、紧凑 padding、固定列宽。

**Don't**
- 不要引入新字体、新配色体系、暗色模式。
- 不要用重阴影、渐变、大圆角（>8px）做装饰。
- 不要给「是/否」等布尔状态用不一致的样式（必须统一为标签）。
- 不要在列表里用超出 13px 的字号。

## 迭代

- 设计演进时改本文档并提交（git 版本化）。
- 与代码冲突时：先改代码对齐文档，或确认现状更优后更新文档数值。
- 新增组件时按 `components:` token 格式补条目。
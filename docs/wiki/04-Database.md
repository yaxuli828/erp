# 04 · 数据库（MySQL 8.4 / erp 库）

Schema 全部来自 [backend/migrations/](file:///Users/liyaxu/Documents/trae_projects/ERP/backend/migrations)，InnoDB + utf8mb4_unicode_ci。回放由 [dev/replay-migrations.sh](file:///Users/liyaxu/Documents/trae_projects/ERP/dev/replay-migrations.sh) 统一管理，**按文件名数字序、经 `schema_migrations` 表跟踪版本、幂等可重复执行**（dev-macos.sh / bootstrap.sh 均调用它；docker compose 首次空库启动仍走 `/docker-entrypoint-initdb.d` 全量执行）。改造前建的存量库首次运行时，脚本会把基线 `20261206000022` 及之前的迁移标记为已应用，只回放之后的新迁移。

## 1. ER 关系

```mermaid
erDiagram
    users ||--o{ user_roles : ""
    roles ||--o{ user_roles : ""
    roles ||--o{ role_permissions : ""
    permissions ||--o{ role_permissions : "state: allow/deny"
    categories ||--o{ categories : "parent_id 自关联(level 1~3)"
    categories ||--o{ products : "category_id"
    units ||--o{ products : "unit 名称引用(类型须匹配)"
    units ||--o{ product_units : "from_unit/to_unit 名称引用"
    products ||--o{ product_barcodes : "一品多条码 is_primary"
    products ||--o{ product_units : "多单位转换链 sort_order"

    users {
        bigint id PK
        string username UK
        string password_hash "bcrypt"
        string display_name
        enum role "legacy 冗余列 admin/operator"
    }
    roles {
        bigint id PK
        string code UK "admin 为内置 is_system"
        string name
        string remark
        tinyint is_system
    }
    permissions {
        bigint id PK
        string code UK "menu:/btn:/data:"
        enum type "menu/button/data"
        string name
        string parent_code "菜单树"
        int sort_order
    }
    user_roles {
        bigint id PK
        bigint user_id FK
        bigint role_id FK
    }
    role_permissions {
        bigint id PK
        bigint role_id FK
        bigint permission_id FK
        enum state "allow/deny(none=无记录)"
    }
    units {
        bigint id PK
        string name UK
        enum unit_type "weight/count"
        double base_rate "计重换算率(基准克)"
        enum source "system/custom"
        string alias
    }
    categories {
        bigint id PK
        string name "同级唯一(应用层)"
        int level "1~3"
        bigint parent_id "NULL=一级"
    }
    products {
        bigint id PK
        string code UK "SP+10位序号"
        string name "同分类唯一(应用层)"
        bigint category_id FK
        enum product_type "weight/count 不可改"
        string unit "引用 units.name"
        string spec
        string brand
        tinyint multi_unit "是否开启多单位"
    }
    product_barcodes {
        bigint id PK
        bigint product_id FK
        string barcode UK "全局唯一"
        tinyint is_primary
    }
    product_units {
        bigint id PK
        bigint product_id FK
        int sort_order "链上级序 从0起"
        string from_unit "引用 units.name"
        string to_unit "引用 units.name"
        double qty "1个to=qty个from(计重首级存0)"
        double gross_weight "毛重(仅计重首级)"
        double tare_weight "皮重(仅计重首级)"
        double net_weight "净重=毛重-皮重(仅计重首级)"
    }
```

文字版关系概览：

```
users ──< user_roles >── roles ──< role_permissions >── permissions
  │                                                            │
  │ role(legacy列)                              code/type/parent_code
  │
units（source: system/custom；base_rate 计重换算率）
categories（parent_id 自关联，level 1~3）
products ──> categories（category_id）
        ──> units（unit 名称引用，按 unit_type 校验）
        ──< product_barcodes（一品多条码，is_primary）
        ──< product_units（多单位转换链，sort_order 级序；from/to 引用 units.name）
        ──< batch_product_templates（商品 1:1 绑定模版，product_id UNIQUE）
batch_templates ──< batch_template_attrs（属性清单，同模版内属性名唯一）
             ──< batch_template_attr_options（枚举候选值，同属性内唯一）
```

## 2. 迁移脚本清单（按回放顺序）

| 文件 | 内容 |
|---|---|
| `000002_create_users` | `users` 表（username 唯一、password_hash、display_name、legacy `role ENUM('admin','operator')`） |
| `000005_create_units_categories` | `units` 表 + 内置计重单位种子（g/kg/T/两/斤/公斤，base_rate 以克为基准）+ 常用计数单位（件/个/包/片/盒）；categories 表 |
| `000006_drop_products_categories` | 清理早期骨架遗留表 |
| `000007_create_rbac` | RBAC 四表：`roles`（is_system）、`permissions`（type: menu/button/data，parent_code，sort_order）、`user_roles`、`role_permissions`；内置 admin 角色 + 初始权限点；存量用户绑定 admin |
| `000008_refine_permissions` | 权限点细化：拆出 用户/角色子菜单、搜索/列设置/分页按钮、单位列级数据权限 `data:units:col:*`；删除 operator 内置角色相关 |
| `000009_permission_states` | `role_permissions` 增加 `state` 列（allow/deny），实现三态 |
| `000010_drop_operator_role` | 删除 operator 角色（角色改为纯用户自定义） |
| `000011_split_permission_menus` | 权限管理拆分为 `menu:permission:users` / `menu:permission:roles` |
| `000012_create_categories` | （分类表完善 + `btn:categories:*` 权限点） |
| `000013~000017` | 各模块补充权限点：分类搜索/列、单位导入、商品导入相关 |
| `000018_create_products` | `products` 表 + `menu:maintenance`、`btn:maintenance:*` 权限点 |
| `000019_add_product_code` | `products.code` 列（`SP`+10 位序号，唯一），历史数据按 id 回填 |
| `000020_product_update_perm` | 商品编辑权限点 |
| `000021_product_barcodes` | `product_barcodes` 子表（barcode 全局唯一），历史主条码迁入后 **DROP products.barcode 列** |
| `000022_product_delete_perm` | 商品删除权限点 |
| `000023_user_token_version` | `users.token_version` 列（登录态版本，改密码 +1 使旧 JWT 失效）；**幂等**（information_schema 检查后 ALTER，兼容 docker initdb 已执行过的场景） |
| `000024_product_code_seq` | `product_code_seq` 单行序号表（商品编码原子取号）；**幂等**（CREATE IF NOT EXISTS + INSERT IGNORE，重复执行不重置序号） |
| `000025_fk_constraints` | 外键约束：`user_roles`→users/roles、`role_permissions`→roles/permissions、`product_barcodes`→products（均 ON DELETE CASCADE）；先清理历史孤儿行，再按 information_schema 判断后添加，**幂等** |
| `000026_audit_logs` | `audit_logs` 审计日志表（actor/action/target/detail/created_at）；记录改密码、删除用户、用户导入等敏感操作；**幂等**（CREATE IF NOT EXISTS） |
| `000027_unique_name_constraints` | 唯一键兜底：products `uq_products_name_cat (name, category_id)`；categories 经生成列 `parent_key=COALESCE(parent_id,0)` 建 `uq_categories_name_parent (name, parent_key)`（NULL 归一，规避唯一索引多 NULL 共存）；先去重（保留最小 id）再建约束（可能留下悬空 parent_id/category_id，由 000029 清理）；**幂等** |
| `000028_product_unit_index` | `products.unit` 索引（单位占用检查/删除防护的查询路径） |
| `000029_fix_dangling_category_refs` | 清理 000027 去重留下的悬空引用：子分类 parent_id 重映射到 MIN(id)；悬空商品连同条码删除；**幂等**（level 一致性由 000030 修复） |
| `000030_fix_category_levels` | 分类 level 一致性修复：level 恒等于父级 level+1（顶级为 1，按祖先深度 CASE 计算，派生表包裹规避 1093）；**幂等** |
| `000031_batch_templates` | 批次模版：4 表（`batch_templates` / `batch_template_attrs` / `batch_template_attr_options` / `batch_product_templates`，外键均 CASCADE，`product_id UNIQUE` 实现一商品一模版）+ 7 个权限点（`menu:batch_template` 挂 menu:products sort 4、按钮/数据点挂菜单下）；CREATE TABLE IF NOT EXISTS + INSERT IGNORE，**幂等** |
| `000032_product_brand` | `products.brand` 列（品牌，可选文本，同 spec 处理方式） |
| `000033_product_multi_unit` | 多单位：`products.multi_unit` 开关列 + `product_units` 转换链子表（`uq_pu_product_sort`；FK product CASCADE、from/to→units RESTRICT）；**幂等**（information_schema 判断后加列/建约束） |
| `schema_migrations` | 由回放脚本自动维护的版本表（filename PK, applied_at），非业务表 |

## 3. 表结构摘要

### users

| 列 | 类型 | 说明 |
|---|---|---|
| id | BIGINT AI PK | |
| username | VARCHAR(64) UNIQUE | 登录名 |
| password_hash | VARCHAR(255) | bcrypt |
| display_name | VARCHAR(64) | |
| role | ENUM('admin','operator') | **legacy 冗余列**：与 user_roles 中是否有 admin 角色保持同步，JWT 载荷与前端展示仍在用 |
| token_version | INT DEFAULT 0 | 登录态版本：签发 JWT 时写入 `tv`；修改密码 +1，与 tv 不一致的令牌视为已撤销 |
| created_at / updated_at | DATETIME | 自动维护 |

（`created_by` / `updated_by` 由后续迁移补充。）

### units

| 列 | 说明 |
|---|---|
| name | UNIQUE 单位名称 |
| unit_type | ENUM('weight','count') |
| base_rate | DOUBLE NULL，计重单位相对克(g)的换算率（kg=1000, T=1e6, 两=50, 斤=500） |
| source | ENUM('system','custom')：system 内置不可改删 |
| alias | 别名 |

### categories

`id, name, level(1~3), parent_id(NULL=一级), created_by/updated_by, 时间戳`。同级名称唯一由应用层保证。

### products

| 列 | 说明 |
|---|---|
| code | VARCHAR(12) UNIQUE，`SP` + 10 位递增序号；经 `product_code_seq` 行锁 + `LAST_INSERT_ID` 原子取号 |
| name | 商品名（同分类下唯一，应用层校验） |
| category_id | FK 语义 → categories |
| product_type | ENUM('weight','count')，**创建后不可改** |
| unit | 单位名称字符串（引用 units.name，类型须与 product_type 匹配） |
| spec | 规格 |
| brand | 品牌（VARCHAR(128)，可选文本） |
| multi_unit | TINYINT(1) 是否开启多单位（开启后 product_units 存转换链） |

### product_barcodes

`product_id, barcode(全局 UNIQUE), is_primary`。一品多条码；主条码在应用层保证唯一。

### product_units（多单位转换链，迁移 `000033`）

一行 = 一级转换：`1 个 to_unit = qty 个 from_unit`。首级 `from_unit` 恒为商品基本单位，后续级 from = 上一级 to（应用层校验链式连续与单位不重复）。

- 计重商品首级为 **计重→计数**：`gross_weight` 必填（>0）；`tare_weight` 可留空（缺省 0，须 ≥0 且毛>皮），`net_weight = 毛重 - 皮重` 应用层计算冗余存储，`qty` 存 0；后续级 计数→计数（`qty > 0`）。
- 计数商品各级均为 计数→计数（`qty > 0`）。
- **不允许 计重→计重**：units 内置 base_rate 比例，`/api/units/convert` 已覆盖两两换算。
- FK：`product_id`→products CASCADE；`from_unit`/`to_unit`→units(name) RESTRICT（被链引用的单位不可删，与 products.unit 占用防护同口径）。`uq_pu_product_sort (product_id, sort_order)`。

### 批次模版四表（迁移 `000031`）

- `batch_templates`：`name VARCHAR(64) UNIQUE`、`remark`、`created_by/updated_by`、时间戳。
- `batch_template_attrs`：`template_id` FK→batch_templates CASCADE；`name`；`attr_type ENUM('text','textarea','enum','image','video')`；`is_required TINYINT(1)`；`default_value VARCHAR(255) NULL`；`sort_order`；`uq_btattr_name (template_id, name)` + `idx_btattr_tpl`。
- `batch_template_attr_options`：`attr_id` FK→batch_template_attrs CASCADE；`option_value`；`sort_order`；`uq_attr_option (attr_id, option_value)`。
- `batch_product_templates`：`template_id` FK→batch_templates CASCADE、`product_id` FK→products CASCADE 且 **UNIQUE（一个商品最多绑定一个模版）**；`idx_bpt_tpl`。

### RBAC 四表

- `roles`：`code UNIQUE, name, remark, is_system`（admin 为内置）。
- `permissions`：`code UNIQUE, type ENUM('menu','button','data'), name, parent_code, sort_order`。**权限目录即配置界面数据源**，无外键约束。
- `user_roles`：`(user_id, role_id)` UNIQUE；外键 → users/roles（CASCADE）。
- `role_permissions`：`(role_id, permission_id)` UNIQUE + `state ENUM('allow','deny')`（"none" 不入库，语义 = 无记录）；外键 → roles/permissions（CASCADE）。

### audit_logs

`actor（操作人）, action（如 user.delete / user.password / user.import）, target, detail, created_at`。后端在改密码、删除用户、用户导入后写入；写失败只告警不影响主流程。迁移 `000026` 建表。

## 4. 权限点全量清单

```
menu:dashboard            仪表盘
menu:products             商品主数据（父）
  menu:units              单位维护
  menu:categories         分类维护
  menu:maintenance        商品维护
  menu:batch_template     批次模版
menu:permission           权限管理（父）
  menu:permission:users   用户管理
  menu:permission:roles   角色管理

btn:units:{create,update,delete,import,search,cols,pager}
btn:categories:{create,update,delete,import,search,cols}
btn:maintenance:{create_weight,create_count,update,delete,search,cols}
btn:batch_template:{create,update,delete,bind}
btn:permission:{create,update,delete,import,cols}

data:units:all            单位数据-全部
data:units:own            单位数据-仅本人
data:units:col:{name,unit_type,source,alias,created_by,created_at,updated_by,updated_at}
data:batch_template:all   模版数据-全部
data:batch_template:own   模版数据-仅本人
```

> 约定（README「权限同步约定」）：新增菜单/按钮/数据范围/表格列必须同步在迁移脚本中 `INSERT IGNORE` 注册权限点，前端按 `session.can(...)` 门控，后端写接口 `require_perm` 校验。
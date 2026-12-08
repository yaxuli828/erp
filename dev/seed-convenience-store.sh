#!/bin/sh
# 便利店标准品类种子数据：三级分类树 + 真实商品（走 API，权限/校验全链路）
# 用法：sh dev/seed-convenience-store.sh
set -e
BASE="http://localhost:8080/api"

TOKEN=$(curl -s -X POST "$BASE/auth/login" -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"123456"}' | python3 -c "import sys,json;print(json.load(sys.stdin)['token'])")
H="Authorization: Bearer $TOKEN"
CT="Content-Type: application/json"

mkcat() {
  # $1=name $2=parent_id(可空) → 输出新分类 id
  if [ -n "$2" ]; then
    curl -s -X POST -H "$H" -H "$CT" "$BASE/categories" -d "{\"name\":\"$1\",\"parent_id\":$2}" | python3 -c "import sys,json;print(json.load(sys.stdin)['id'])"
  else
    curl -s -X POST -H "$H" -H "$CT" "$BASE/categories" -d "{\"name\":\"$1\"}" | python3 -c "import sys,json;print(json.load(sys.stdin)['id'])"
  fi
}

mkprod() {
  # $1=name $2=category_id $3=weight|count $4=unit $5=spec $6=barcode
  curl -s -X POST -H "$H" -H "$CT" "$BASE/products" \
    -d "{\"name\":\"$1\",\"category_id\":$2,\"product_type\":\"$3\",\"unit\":\"$4\",\"spec\":\"$5\",\"barcode\":\"$6\"}" \
    -o /dev/null -w "%{http_code}"
  echo " $1"
}

echo "== 一级：休闲食品 / 饮料冲调 / 粮油调味 / 方便速食 / 个人护理 / 日用百货 =="
C_SNACK=$(mkcat 休闲食品)
C_DRINK=$(mkcat 饮料冲调)
C_GRAIN=$(mkcat 粮油调味)
C_INSTANT=$(mkcat 方便速食)
C_CARE=$(mkcat 个人护理)
C_DAILY=$(mkcat 日用百货)

echo "== 二级 =="
S_CHIP=$(mkcat 薯片薯条 $C_SNACK)
S_NUT=$(mkcat 坚果炒货 $C_SNACK)
S_BISCUIT=$(mkcat 饼干糕点 $C_SNACK)
S_CANDY=$(mkcat 糖果巧克力 $C_SNACK)
S_JERKY=$(mkcat 肉类零食 $C_SNACK)
D_WATER=$(mkcat 包装水 $C_DRINK)
SODA=$(mkcat 碳酸饮料 $C_DRINK)
D_TEA=$(mkcat 茶饮料 $C_DRINK)
D_JUICE=$(mkcat 果汁饮料 $C_DRINK)
D_MILK=$(mkcat 乳饮料 $C_DRINK)
D_COFFEE=$(mkcat 咖啡 $C_DRINK)
G_OIL=$(mkcat 食用油 $C_GRAIN)
Sauce=$(mkcat 酱油醋 $C_GRAIN)
G_NOODLE=$(mkcat 挂面方便面 $C_GRAIN)
I_CUP=$(mkcat 方便速食 $C_INSTANT)
P_SHAMPOO=$(mkcat 洗发护发 $C_CARE)
P_BATH=$(mkcat 沐浴清洁 $C_CARE)
P_TISSUE=$(mkcat 纸品湿巾 $C_DAILY)
P_DAILY2=$(mkcat 日用杂品 $C_DAILY)

echo "== 三级 =="
T1=$(mkcat 薯片 $S_CHIP); T2=$(mkcat 薯条 $S_CHIP)
T3=$(mkcat 坚果 $S_NUT); T4=$(mkcat 炒货 $S_NUT)
T5=$(mkcat 饼干 $S_BISCUIT); T6=$(mkcat 蛋糕面包 $S_BISCUIT)
T7=$(mkcat 糖果 $S_CANDY); T8=$(mkcat 巧克力 $S_CANDY)
T9=$(mkcat 肉脯肉干 $S_JERKY); T10=$(mkcat 卤味零食 $S_JERKY)
T11=$(mkcat 矿泉水 $D_WATER); T12=$(mkcat 纯净水 $D_WATER)
T13=$(mkcat 可乐 $SODA); T14=$(mkcat 汽水 $SODA)
T15=$(mkcat 茶饮 $D_TEA)
T16=$(mkcat 浓缩果汁 $D_JUICE); T17=$(mkcat 果味饮料 $D_JUICE)
T18=$(mkcat 乳酸菌饮料 $D_MILK); T19=$(mkcat 含乳饮料 $D_MILK)
T20=$(mkcat 速溶咖啡 $D_COFFEE); T21=$(mkcat 即饮咖啡 $D_COFFEE)
T22=$(mkcat 花生油 $G_OIL); T23=$(mkcat 菜籽油 $G_OIL)
T24=$(mkcat 酱油 $Sauce); T25=$(mkcat 醋 $Sauce)
T26=$(mkcat 挂面 $G_NOODLE); T27=$(mkcat 方便面 $G_NOODLE)
T28=$(mkcat 杯面 $I_CUP); T29=$(mkcat 自热食品 $I_CUP)
T30=$(mkcat 洗发水 $P_SHAMPOO); T31=$(mkcat 护发素 $P_SHAMPOO)
T32=$(mkcat 沐浴露 $P_BATH); T33=$(mkcat 香皂 $P_BATH)
T34=$(mkcat 卷纸 $P_TISSUE); T35=$(mkcat 抽纸 $P_TISSUE); T36=$(mkcat 湿巾 $P_TISSUE)
T37=$(mkcat 电池 $P_DAILY2); T38=$(mkcat 雨伞雨具 $P_DAILY2)

echo "== 补充计数单位（瓶/桶/罐/把/块/排/卡/杯）=="
for u in 瓶 桶 罐 把 块 排 卡 杯; do
  curl -s -X POST -H "$H" -H "$CT" "$BASE/units" -d "{\"name\":\"$u\",\"unit_type\":\"count\"}" -o /dev/null -w "%{http_code} 单位$u "
done; echo

echo "== 商品（名称/分类/类型/单位/规格/条码）=="
mkprod 乐事薯片原味 $T1 count 包 "70g" 6920202800123
mkprod 乐事薯片黄瓜味 $T1 count 包 "70g" 6920202800222
mkprod 品客薯片烧烤味 $T1 count 筒 "110g" 4901502029066
mkprod 好丽友好友趣薯片 $T1 count 袋 "135g" 6901234500017
mkprod 乐事无限薯条番茄味 $T2 count 杯 "110g" 6920202801234
mkprod 可比克薯条烧烤味 $T2 count 袋 "105g" 6925303720015
mkprod 恰恰原味瓜子 $T3 count 袋 "150g" 6921234500012
mkprod 三只松鼠碧根果 $T3 count 袋 "120g" 6931234500128
mkprod 良品铺子腰果 $T3 count 袋 "110g" 6935623100019
mkprod 华味亨西瓜子 $T4 count 袋 "160g" 6912345600014
mkprod 世壮焦糖味瓜子 $T4 count 袋 "150g" 6912345600021
mkprod 奥利奥夹心饼干 $T5 count 袋 "116g" 6901668001234
mkprod 太平梳打饼干 $T5 count 袋 "100g" 4891234500018
mkprod 嘉士利威化饼干 $T5 count 袋 "96g" 6923450600011
mkprod 达利园法式软面包 $T6 count 袋 "200g" 6923450600028
mkprod 好丽友派 $T6 count 盒 "6枚" 6901234500231
mkprod 徐福记沙琪玛 $T6 count 袋 "180g" 6921336800015
mkprod 阿尔卑斯硬糖 $T7 count 袋 "100g" 6920907800019
mkprod 徐福记橡皮糖 $T7 count 袋 "90g" 6921336800022
mkprod 德芙牛奶巧克力 $T8 count 排 "43g" 6914973600012
mkprod 士力架花生夹心 $T8 count 条 "51g" 6914973600128
mkprod 金丝猴奶糖 $T8 count 袋 "100g" 6920998800013
mkprod 靖江猪肉脯 $T9 count 袋 "100g" 6912345678012
mkprod 无穷盐焗鸡腿 $T9 count 袋 "80g" 6925303720121
mkprod 绝味鸭脖 $T10 count 袋 "120g" 6935623100026
mkprod 周黑鸭鸭翅 $T10 count 袋 "110g" 6935623100033
mkprod 农夫山泉天然水 $T11 count 瓶 "550ml" 6921168500019
mkprod 怡宝纯净水 $T12 count 瓶 "555ml" 6901234567012
mkprod 娃哈哈纯净水 $T12 count 瓶 "596ml" 6902083880123
mkprod 可口可乐 $T13 count 瓶 "500ml" 6920152400013
mkprod 百事可乐 $T13 count 瓶 "500ml" 6920152400129
mkprod 雪碧柠檬味 $T14 count 瓶 "500ml" 6920152400235
mkprod 芬达橙味汽水 $T14 count 瓶 "500ml" 6920152400341
mkprod 康师傅冰红茶 $T15 count 瓶 "500ml" 6920152400457
mkprod 统一绿茶 $T15 count 瓶 "500ml" 6920152400563
mkprod 东方树叶茉莉花茶 $T15 count 瓶 "500ml" 6920152400679
mkprod 美汁源果粒橙 $T16 count 瓶 "420ml" 6920152400785
mkprod 汇源100%橙汁 $T16 count 盒 "1L" 6921336800121
mkprod 哇哈哈AD钙奶 $T17 count 瓶 "450ml" 6902083880239
mkprod 养乐多活菌型 $T18 count 排 "5瓶" 4901502029127
mkprod 味动力乳酸菌 $T18 count 瓶 "100ml" 6920907800125
mkprod 六个核桃 $T19 count 罐 "240ml" 6921336800237
mkprod 银鹭花生牛奶 $T19 count 罐 "240ml" 6921336800343
mkprod 雀巢速溶咖啡1+2 $T20 count 条 "15g×7" 6914973600234
mkprod 麦斯威尔速溶咖啡 $T20 count 盒 "15g×15" 6914973600340
mkprod 星巴克星倍优即饮 $T21 count 瓶 "268ml" 6914973600456
mkprod 咖世家即饮咖啡 $T21 count 瓶 "270ml" 6914973600562
mkprod 鲁花5S花生油 $T22 weight 桶 "5L" 6902538000019
mkprod 金龙鱼玉米油 $T22 weight 桶 "5L" 6921336800459
mkprod 多力葵花籽油 $T23 weight 瓶 "5L" 6921336800565
mkprod 海天生抽酱油 $T24 count 瓶 "500ml" 6901234567128
mkprod 厨邦金标生抽 $T24 count 瓶 "500ml" 6921336800671
mkprod 镇江香醋 $T25 count 瓶 "500ml" 6920907800231
mkprod 陈醋5年窖 $T25 count 瓶 "450ml" 6920907800347
mkprod 陈克明挂面 $T26 count 袋 "800g" 6921336800787
mkprod 金沙河龙须面 $T26 count 袋 "900g" 6921336800893
mkprod 康师傅红烧牛肉面 $T27 count 袋 "5连包" 6920152400891
mkprod 统一老坛酸菜牛肉面 $T27 count 袋 "5连包" 6920152400907
mkprod 汤达人豚骨拉面 $T28 count 杯 "130g" 6920152401010
mkprod 合味道海鲜杯面 $T28 count 杯 "83g" 4901502029233
mkprod 自嗨锅自热火锅 $T29 count 盒 "465g" 6935623100132
mkprod 莫小仙自热米饭 $T29 count 盒 "260g" 6935623100248
mkprod 海飞丝去屑洗发水 $T30 count 瓶 "400ml" 6901234567234
mkprod 潘婷顺滑洗发水 $T30 count 瓶 "400ml" 6901234567340
mkprod 蜂花护发素 $T31 count 瓶 "450ml" 6920907800453
mkprod 舒肤佳沐浴露 $T32 count 瓶 "400ml" 6901234567456
mkprod 六神清凉沐浴露 $T32 count 瓶 "450ml" 6920907800569
mkprod 舒肤佳香皂 $T33 count 块 "115g" 6901234567562
mkprod 威露士洗手液 $T33 count 瓶 "225ml" 6921336800999
mkprod 维达卷纸 $T34 count 提 "10卷" 6921336801118
mkprod 清风卷纸 $T34 count 提 "10卷" 6921336801224
mkprod 心相印抽纸 $T35 count 包 "3层100抽×3" 6921336801330
mkprod 清风抽纸 $T35 count 提 "8包" 6921336801446
mkprod 心相印湿巾 $T36 count 包 "80抽" 6921336801552
mkprod 南孚5号电池 $T37 count 卡 "4粒" 6920907800675
mkprod 双鹿7号电池 $T37 count 卡 "4粒" 6920907800781
mkprod 天堂自动折叠伞 $T38 count 把 "直径105cm" 6921336801668
echo "== 完成 =="
docker exec erp-mysql mysql --default-character-set=utf8mb4 -uroot -proot erp -N -e "SELECT COUNT(*) AS cats FROM categories; SELECT COUNT(*) AS prods FROM products;" 2>/dev/null
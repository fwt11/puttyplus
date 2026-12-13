# 随包图标主题（PuttyPlus）

## 为什么要有这个

字体统一了还不够 —— **图标**同样会随系统变：同一份代码在 Linux 上用的是
发行版的图标主题，在 Windows 上用的是打包环境附带的 Adwaita ⇒
**版本不同 ⇒ 同一个图标画得不一样**。

⇒ 把**实际用到的那些**图标抽出来，做成自己的图标主题 `PuttyPlus`，
   **随包携带** ⇒ 两端画的是同一批 SVG。

## 内容

- `PuttyPlus/index.theme` —— 主题定义（`Inherits=Adwaita,hicolor`
  ⇒ 主题里没有的图标继续往系统主题找，**不会**变成缺图占位符）。
- `PuttyPlus/symbolic/<类别>/<名字>-symbolic.svg` —— 93 个图标。
- `manifest.txt` —— 图标名清单（`tools/build_icon_theme.py --check` 拿它对账）。

⚠️ **只带用到的**（93 个）：整个 Adwaita 有 600 多个 symbolic 图标、几十 MB
   ⇒ 全带进仓库既臃肿又没必要。

## 来源与许可

- 上游：**Adwaita 图标主题**（GNOME 项目）—— 取其 `symbolic/` 下的 SVG。
- 许可：**CC-BY-SA-3.0 或 LGPL-3**（见 `LICENSE`）。
  ⇒ 本项目按 **LGPL-3** 一支分发（Adwaita 是双许可，任选其一即可）。

## 有 8 个图标 Adwaita 里压根没有

查过上游 `gnome-icon-theme`（连最新版的 Adwaita 也没有）⇒
**两个平台今天都是缺图占位符**。

⇒ `tools/build_icon_theme.py` 里的 `ALIASES` 给它们各指定一个
   **语义相近的 Adwaita 图标**顶上（见脚本里的对照表）⇒
   至少两端画的是同一个东西，不再一个平台有图、一个平台没图。

## 怎么重新生成

```bash
python3 tools/build_icon_theme.py            # 从系统 Adwaita 重新抽
python3 tools/build_icon_theme.py --check    # 只对账（CI 用）
```

⚠️ 生成脚本会**清空并重建** `PuttyPlus/` 目录 ⇒ 别手改里面的 SVG。
⚠️ 源码里新增了图标名 ⇒ 重新跑一次生成脚本 ⇒ 别忘了把新图标一起提交。

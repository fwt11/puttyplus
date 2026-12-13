# 随包字体

这两套界面字体**随包携带**（进仓库、进 deb / tar / Windows 安装包 / 绿色包）。

## 为什么不用系统的字体

「Linux 与 Windows 界面观感一致」这件事，落到代码上就是：**两端必须用同一份字体文件**。
只要还依赖系统字体 ⇒ 字宽、行高、换行、抗锯齿、hinting 全部随系统变 ⇒
同一个界面在两个系统上「看着像两个软件」。

⇒ 固定主题（浅色 / 深色 / 高对比）在 CSS 里**显式写死**字体族
   （见 `src/visual_assets.rs` 的 `UI_FAMILY` / `MONO_FAMILY`），
   终端默认西文 / 汉字字体也统一成随包那两款。

## 带了哪几款

| 文件 | 字体族 | 字重 | 用途 |
|---|---|---|---|
| `NotoSans-Regular.ttf` | Noto Sans | Regular | 界面西文 |
| `NotoSans-Bold.ttf` | Noto Sans | Bold | 界面西文（粗） |
| `NotoSansMono-Regular.ttf` | Noto Sans Mono | Regular | 终端西文 / 等宽技术值 |
| `NotoSansMono-Bold.ttf` | Noto Sans Mono | Bold | 等宽粗体 |
| `NotoSansCJKsc-Regular.otf` | Noto Sans CJK SC | Regular | 界面 + 终端汉字 |
| `NotoSansCJKsc-Bold.otf` | Noto Sans CJK SC | Bold | 汉字粗体 |

⚠️ **为什么汉字用 Noto Sans CJK 而不是再带一套 Mono CJK**：终端里
   「汉字段横向拉满两格」是 ghostty 与 VTE 都有的逻辑 ⇒ 两端字形一样就行，
   少带两张大字体（每张 16MB）。

⚠️ **为什么不裁字符集**：终端要显示远程输出里的任意汉字 ⇒ 裁了就缺字。

## 来源与许可

- 上游项目：**Noto**（Google）—— `notofonts/notofonts.github.io`（拉丁）
  与 `notofonts/noto-cjk`（汉字）。
- 许可：**SIL Open Font License 1.1**（见同目录 `OFL.txt`）。
- 每个文件的原始地址与 **SHA-256** 记在 `manifest.json` 里
  ⇒ 构建期**不访问网络**、也不追上游 `main` 的最新状态。

## 怎么更新

```bash
bash tools/fetch_fonts.sh          # 重新抓（断点续传；优先 jsDelivr 镜像）
python3 tools/check_assets.py      # 校验：文件齐不齐、哈希对不对
```

⚠️ **上游换了文件** ⇒ `manifest.json` 里的 SHA-256 会对不上 ⇒
   `tools/check_assets.py` 会红 ⇒ 这正是它存在的意义
   （防止「字体被静默换掉 ⇒ 某个用户机器上观感悄悄变了」）。

⚠️ **不要手工改 `manifest.json` 里的哈希** ⇒ 校验脚本会红。
   要改就重新跑上面的抓取 + 重新生成清单。

## 运行时怎么被用上

- **Linux**：启动时（GTK 初始化之前）把本目录交给 fontconfig
  （`src/fontfix.rs`）⇒ Pango 能扫到这些字体。
- **Windows**：启动时（建任何控件之前）逐个文件调 Pango 的
  `pango_font_map_add_font_file`（`src/platform/fonts.rs`）
  ⇒ **只在本进程可见**，不装进用户的系统字体表。

两个平台都失败时 ⇒ 程序照常运行，退回系统字体（并在日志里说清楚），
**不会**谎称「视觉统一已生效」。

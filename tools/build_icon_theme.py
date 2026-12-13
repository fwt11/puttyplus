#!/usr/bin/env python3
"""从源码里用到的图标名，抽取一份**随包的图标主题**。

## 为什么要有这个

「Linux 与 Windows 界面观感一致」不只是字体的事 —— **图标**同样会变：
同一份代码在 Linux 上用的是发行版的 Adwaita，在 Windows 上用的是
gvsbuild 附带的 Adwaita ⇒ **版本不同 ⇒ 同一图标画得不一样**。

⇒ 把**实际用到的那些**图标（源码里出现的全部 `*-symbolic`）抽出来，
   做成一个自己的图标主题 `PuttyPlus`，**随包携带** ⇒ 两端画的是同一批 SVG。

⚠️ **只抽用到的**（本项目用到 93 个）：整个 Adwaita 有 633 个 symbolic 图标、
   几十 MB ⇒ 全带进仓库既臃肿又没必要（剩下的靠 `Inherits=Adwaita` 兜底）。

用法：
    python3 tools/build_icon_theme.py            # 生成/刷新主题
    python3 tools/build_icon_theme.py --check    # 只检查「齐不齐」，不改文件
"""

from __future__ import annotations

import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src"
OUT = ROOT / "assets" / "icons" / "PuttyPlus"
MANIFEST = ROOT / "assets" / "icons" / "manifest.txt"

# 上游图标主题（**只用 Adwaita**）。
#
# ⚠️ **为什么不用 Papirus 之类的主题补缺**：Papirus 的画风与 Adwaita **不一样**
#   ⇒ 混在一个界面里反而「花」⇒ 宁可少几个，也保持整屏同一套画风。
UPSTREAM_DIRS = [
    Path("/usr/share/icons/Adwaita/symbolic"),
]

# ⚠️ **Adwaita 里压根没有的图标**（查过 upstream 的 gnome-icon-theme：
#   连最新版的 Adwaita 都没有 ⇒ 两个平台**今天都是缺图占位符**）。
#   ⇒ 这里给它们指定一个**语义相近的 Adwaita 图标**顶上：
#   至少两端画的是同一个东西，不再一个平台有图一个平台没图。
ALIASES = {
    # 数据库：Adwaita 没有「数据库」图标 ⇒ 用硬盘柱体
    # （本项目 src/sidebar.rs 里本来就这么用，见那里的注释）。
    "database-symbolic": "drive-harddisk-symbolic",
    # 展开箭头：Adwaita 的 go-next 就是右向尖角。
    "go-right-symbolic": "go-next-symbolic",
    # 播放：媒体播放列表的「开始」就是播放三角。
    "media-playlist-start-symbolic": "media-playback-start-symbolic",
    # 导出/导入：文档送出去 / 打开文档。
    "document-export-symbolic": "document-send-symbolic",
    "document-import-symbolic": "document-open-symbolic",
    # 徽标：默认头像 / 刷新（同步）。
    "emblem-default-symbolic": "avatar-default-symbolic",
    "emblem-synchronizing-symbolic": "view-refresh-symbolic",
    # HTML 文件：通用文本文档。
    "text-html-symbolic": "text-x-generic-symbolic",
}

THEME_NAME = "PuttyPlus"

# 目录名 → Context（照抄 Adwaita 的约定）。
CONTEXTS = {
    "actions": "Actions",
    "apps": "Applications",
    "categories": "Categories",
    "devices": "Devices",
    "emblems": "Emblems",
    "emotes": "Emotes",
    "legacy": "Legacy",
    "mimetypes": "MimeTypes",
    "places": "Places",
    "status": "Status",
    "ui": "Ui",
}

ICON_RE = re.compile(r'"([a-z0-9][a-z0-9-]*-symbolic)"')


def collect_icon_names() -> set[str]:
    """源码里出现的全部 `*-symbolic` 图标名。"""
    names: set[str] = set()
    for p in sorted(SRC.rglob("*.rs")):
        text = p.read_text(encoding="utf-8", errors="replace")
        names.update(ICON_RE.findall(text))
    return names


def find_upstream(name: str) -> tuple[Path, str] | None:
    """在上游主题里找这个图标 ⇒ (文件, 目录名)。"""
    for base in UPSTREAM_DIRS:
        if not base.is_dir():
            continue
        for sub in sorted(base.iterdir()):
            if not sub.is_dir():
                continue
            f = sub / f"{name}.svg"
            if f.is_file():
                return f, sub.name
    return None


def resolve(name: str) -> tuple[Path, str] | None:
    """找图标的实际来源文件（找不到就用别名顶）。"""
    hit = find_upstream(name)
    if hit is not None:
        return hit
    alias = ALIASES.get(name)
    if alias:
        return find_upstream(alias)
    return None


def build() -> int:
    names = collect_icon_names()
    print(f"源码里用到 {len(names)} 个 symbolic 图标")

    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir(parents=True)

    used_dirs: dict[str, list[str]] = {}
    missing: list[str] = []
    aliased: list[str] = []
    for name in sorted(names):
        direct = find_upstream(name)
        hit = direct if direct is not None else resolve(name)
        if hit is None:
            missing.append(name)
            continue
        if direct is None:
            aliased.append(name)
        src, sub = hit
        dst_dir = OUT / "symbolic" / sub
        dst_dir.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst_dir / f"{name}.svg")
        used_dirs.setdefault(sub, []).append(name)

    if missing:
        print(f"[FAIL] 上游主题里找不到 {len(missing)} 个图标：{missing}", file=sys.stderr)
        return 1

    # ---- index.theme ----
    dirs = sorted(used_dirs)
    lines = [
        "[Icon Theme]",
        f"Name={THEME_NAME}",
        "Comment=PuTTYPlus 随包图标主题（固定的 Adwaita symbolic 子集）",
        "Example=view-refresh-symbolic",
        # ⚠️ 兜底：主题里没有的图标继续往系统的 Adwaita / hicolor 找
        #   ⇒ 少抽一个也不会变成「缺图占位符」。
        "Inherits=Adwaita,hicolor",
        "",
        f"Directories={','.join('symbolic/' + d for d in dirs)},",
        "",
    ]
    for d in dirs:
        lines += [
            f"[symbolic/{d}]",
            f"Context={CONTEXTS.get(d, 'Actions')}",
            "Size=16",
            "MinSize=8",
            "MaxSize=512",
            "Type=Scalable",
            "",
        ]
    (OUT / "index.theme").write_text("\n".join(lines), encoding="utf-8")

    MANIFEST.write_text("\n".join(sorted(names)) + "\n", encoding="utf-8")

    total = sum(1 for _ in OUT.rglob("*.svg"))
    size = sum(f.stat().st_size for f in OUT.rglob("*") if f.is_file())
    print(f"生成 {OUT.relative_to(ROOT)}：{total} 个 SVG，{size / 1024:.0f} KB")
    print(f"目录：{', '.join(dirs)}")
    if aliased:
        print(
            f"其中 {len(aliased)} 个 Adwaita 没有 ⇒ 用语义相近的图标顶上："
            + ", ".join(f"{n} → {ALIASES[n]}" for n in aliased)
        )
    return 0


def check() -> int:
    """检查主题齐不齐（CI 用；不写文件）。"""
    names = collect_icon_names()
    if not MANIFEST.is_file():
        print(f"[FAIL] 缺清单：{MANIFEST}", file=sys.stderr)
        return 1
    have = {l.strip() for l in MANIFEST.read_text(encoding="utf-8").splitlines() if l.strip()}
    missing = sorted(names - have)
    if missing:
        print(f"[FAIL] 主题里少了这些图标：{missing}", file=sys.stderr)
        return 1
    if not (OUT / "index.theme").is_file():
        print(f"[FAIL] 缺 index.theme：{OUT / 'index.theme'}", file=sys.stderr)
        return 1
    for name in sorted(names):
        hits = list(OUT.glob(f"symbolic/*/{name}.svg"))
        if not hits:
            print(f"[FAIL] 主题里没有 {name}.svg", file=sys.stderr)
            return 1
    print(f"随包图标主题齐了：{len(names)} 个图标")
    return 0


if __name__ == "__main__":
    if "--check" in sys.argv:
        sys.exit(check())
    sys.exit(build())

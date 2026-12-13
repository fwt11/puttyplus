#!/usr/bin/env python3
"""校验随包视觉资源（字体）是否齐全、是否被替换过。

⚠️ **为什么要有这个脚本**：本项目的「跨平台视觉一致」依赖**随包携带的那几款
字体**（见 `assets/fonts/README.md`）⇒ 如果字体文件被静默换掉（上游改了、
下载断了、有人手改了），界面观感就会在某个用户机器上悄悄变样，
而 CI 全绿 —— 这类「资源漂移」是最难查的一类回归。

⇒ 本脚本把「文件在不在 + 字节数对不对 + SHA-256 对不对」钉死，
   并接到 CI 与本地打包前。

用法：
    python3 tools/check_assets.py            # 校验并打印明细
    python3 tools/check_assets.py --quiet    # 只在出错时输出

退出码：0 = 全部通过；1 = 有问题（逐条列出）。
"""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path

# 仓库根（脚本在 tools/ 下 ⇒ 上一级）
ROOT = Path(__file__).resolve().parent.parent
FONT_DIR = ROOT / "assets" / "fonts"
MANIFEST = FONT_DIR / "manifest.json"
LICENSE = FONT_DIR / "OFL.txt"

# 清单里**必须**有的字体（与 src/visual_assets.rs 的 FONT_FILES 对应）。
# ⚠️ 少一个都要报错 ⇒ 「忘了带某个字重」这种漏在打包阶段才暴露的问题，
#   要在提交前就红。
REQUIRED_FILES = [
    "NotoSans-Regular.ttf",
    "NotoSans-Bold.ttf",
    "NotoSansMono-Regular.ttf",
    "NotoSansMono-Bold.ttf",
    "NotoSansCJKsc-Regular.otf",
    "NotoSansCJKsc-Bold.otf",
]


def sha256_of(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main(argv: list[str]) -> int:
    quiet = "--quiet" in argv
    problems: list[str] = []

    # ① 清单本身
    if not MANIFEST.is_file():
        print(f"[FAIL] 缺清单：{MANIFEST}", file=sys.stderr)
        return 1
    try:
        manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        print(f"[FAIL] 清单不是合法 JSON：{exc}", file=sys.stderr)
        return 1

    entries = manifest.get("fonts")
    if not isinstance(entries, list) or not entries:
        print("[FAIL] 清单里没有 fonts 数组", file=sys.stderr)
        return 1

    by_file = {}
    for e in entries:
        name = e.get("file")
        if not name:
            problems.append("清单里有条目没有 file 字段")
            continue
        if name in by_file:
            problems.append(f"清单里 {name} 出现了两次")
        by_file[name] = e

    # ② 必需文件一个都不能少
    for name in REQUIRED_FILES:
        if name not in by_file:
            problems.append(f"清单里少了必需字体：{name}")

    # ③ 逐个核对文件
    for name, e in sorted(by_file.items()):
        p = FONT_DIR / name
        if not p.is_file():
            problems.append(f"缺文件：assets/fonts/{name}")
            continue
        size = p.stat().st_size
        want_size = e.get("bytes")
        if isinstance(want_size, int) and size != want_size:
            problems.append(
                f"{name} 大小对不上：清单 {want_size} 字节，实际 {size} 字节"
            )
            continue
        want = e.get("sha256")
        if not want:
            problems.append(f"{name} 清单里没有 sha256")
            continue
        got = sha256_of(p)
        if got != want:
            problems.append(
                f"{name} 内容对不上（SHA-256）：\n"
                f"       清单 {want}\n"
                f"       实际 {got}"
            )
            continue
        if not quiet:
            print(f"[ OK ] {name}  {size:>9} 字节  {e.get('family', '?')} {e.get('style', '?')}")

    # ④ 许可文本
    if not LICENSE.is_file():
        problems.append("缺许可文本：assets/fonts/OFL.txt")
    elif LICENSE.stat().st_size < 1000:
        problems.append("assets/fonts/OFL.txt 太短，不像完整的 OFL 许可文本")

    if problems:
        for p in problems:
            print(f"[FAIL] {p}", file=sys.stderr)
        print(f"\n共 {len(problems)} 个问题。", file=sys.stderr)
        return 1

    if not quiet:
        total = sum((FONT_DIR / n).stat().st_size for n in REQUIRED_FILES)
        print(f"\n随包字体 {len(REQUIRED_FILES)} 个，合计 {total / 1024 / 1024:.1f} MB —— 全部一致。")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

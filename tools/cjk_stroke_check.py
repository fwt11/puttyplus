#!/usr/bin/env python3
"""阶段 216：逐个探针字检查「最底下一横还在不在」。

用法：python3 tools/cjk_stroke_check.py <截图 png> <探针日志>

判据（**按像素**，不看 GTK 的分配高——那个测不出这个 bug）：
每个探针字的**最底下一行墨迹**必须是一条**横画**（宽度 >= 该字最宽墨迹的 45%）。
横画被 hinting 抹掉时，最后一行只剩竖笔 ⇒ 判 FAIL。
"""
import sys
from collections import Counter

from PIL import Image


def load_probes(log_path):
    out = []
    with open(log_path, encoding="utf-8", errors="replace") as fh:
        for line in fh:
            parts = line.split()
            if len(parts) >= 7 and parts[0] == "PROBE" and parts[1].isdigit():
                idx = int(parts[1])
                name = parts[2]
                x, y, w, h = (int(v) for v in parts[3:7])
                out.append((idx, name, x, y, w, h))
    return out


def ink_rows(px, box):
    """返回 [(y, 该行墨迹像素数), ...]（墨迹 = 与背景色差别够大）。"""
    x0, y0, w, h = box
    bg = Counter()
    for y in range(y0, y0 + h):
        for x in range(x0, x0 + w):
            bg[px[x, y]] += 1
    background = bg.most_common(1)[0][0]
    rows = []
    for y in range(y0, y0 + h):
        n = sum(1 for x in range(x0, x0 + w) if abs(px[x, y] - background) > 24)
        rows.append((y, n))
    return rows


def main():
    if len(sys.argv) < 3:
        print("用法：cjk_stroke_check.py <png> <探针日志>", file=sys.stderr)
        return 2
    img = Image.open(sys.argv[1]).convert("L")
    px = img.load()
    probes = load_probes(sys.argv[2])
    if not probes:
        print("探针日志里一个 PROBE 都没有 => 探针没跑起来", file=sys.stderr)
        return 2
    bad = []
    print("截图 %s（%dx%d）" % (sys.argv[1], img.size[0], img.size[1]))
    for _idx, name, x, y, w, h in probes:
        rows = [(yy, n) for yy, n in ink_rows(px, (x, y, w, h)) if n > 0]
        if not rows:
            bad.append((name, "整个字都没有墨迹"))
            print("  FAIL %s: 没有墨迹" % name)
            continue
        widest = max(n for _, n in rows)
        last_y, last_n = rows[-1]
        ratio = last_n / widest if widest else 0.0
        ok = ratio >= 0.45
        print(
            "  %s %-10s 墨迹 %d 行｜最底一行 y=%d 宽 %d（最宽 %d，%.0f%%）"
            % ("PASS" if ok else "FAIL", name, len(rows), last_y, last_n, widest, ratio * 100)
        )
        if not ok:
            bad.append((name, "最底下一行只有 %dpx（最宽 %dpx）=> 底横被抹掉了" % (last_n, widest)))
    if bad:
        print("")
        for name, why in bad:
            print("FAIL %s: %s" % (name, why))
        print("")
        print("=> **中文细横画被抹掉了**（FreeType hinting 把 1px 的横画舍成了 0）")
        print("   修法：给含中日韩字形的字体关掉 hinting（见 src/fontfix.rs）")
        return 1
    print("")
    print("PASS 所有探针字的底横都在 => 中文细笔画没被抹掉")
    return 0


if __name__ == "__main__":
    sys.exit(main())

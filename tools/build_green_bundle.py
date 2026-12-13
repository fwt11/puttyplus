#!/usr/bin/env python3
"""把 PuTTYPlus 打成「自带运行库」的绿色包（给老系统用）。

为什么需要它
------------
目标机器（例如 Debian 11 / Ubuntu 20.04）只有 **GTK3 + glibc 2.31**：

* 我们的二进制要 **glibc >= 2.34**（loader 强需求，低于它直接起不来）；
* 它要 **GTK 4.18 / GLib 2.80 / VTE 0.80**，那些发行版**根本没有 GTK4 包**；
* 那台机器「装不了任何东西」⇒ 不能 apt install，也没法自带 GTK4。

⇒ 做法：**把运行库一起打包**，用**自带的动态链接器**启动 ⇒ 宿主那套
  GTK3 / glibc 2.31 完全不参与（只共用内核）。

产物结构
--------
    puttyplus-green-<版本>/
        puttyplus              主程序
        run.sh                 启动脚本（设环境变量 + 用自带 ld.so 启动）
        check.sh               到目标机上的自检脚本
        lib/                   全部依赖库 + 自带的 ld-linux-x86-64.so.2
        lib/gtk-4.0/4.0.0/immodules/       输入法模块（fcitx5，中文输入要）
        lib/gdk-pixbuf-2.0/2.10.0/loaders/ 图片解码器（PNG 等）
        share/fonts/           随包字体（Noto Sans / Sans Mono / Sans CJK SC）
        share/puttyplus/       程序认的那份随包资源（fonts + icons）
        etc/fonts/fonts.conf   fontconfig 配置（引用宿主字体 + 自带字体）

用法
----
    python3 tools/build_green_bundle.py [--binary release/puttyplus] [--out release/green]

⚠️ 打包机要自带 GTK 4.18 + glibc（本项目在 Debian trixie / Deepin 25 上构建）。
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOADER = "/lib64/ld-linux-x86-64.so.2"

LAUNCHER_SH = """#!/bin/sh
# PuTTYPlus 绿色版启动脚本：自带 glibc + GTK4 栈，不依赖宿主机的库。
DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export LD_LIBRARY_PATH="$DIR/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export GTK_PATH="$DIR/lib/gtk-4.0/4.0.0/immodules${GTK_PATH:+:$GTK_PATH}"
export GDK_PIXBUF_MODULE_FILE="$DIR/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache"
export GIO_MODULE_DIR="$DIR/lib/gio/modules"
export FONTCONFIG_FILE="$DIR/etc/fonts/fonts.conf"
# 用**自带的** ld.so 启动 ⇒ 宿主机的 glibc / GTK3 完全不参与
exec "$DIR/lib/ld-linux-x86-64.so.2" --library-path "$DIR/lib" "$DIR/puttyplus" "$@"
"""

CHECK_SH = r"""#!/bin/sh
# 目标机自检：看依赖是不是真的都落在包里（不该出现宿主机的路径）
#
# ⚠️ 必须设 LD_LIBRARY_PATH：glibc 的 --library-path 选项**不生效**
#    （实测：只给 --library-path 时，依赖照样解析到宿主机的 /lib/...）
DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export LD_LIBRARY_PATH="$DIR/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
echo "=== 宿主 glibc（应该很老，但不影响我们）==="
ldd --version 2>&1 | head -1
echo "=== 用自带 ld.so 看解析结果 ==="
"$DIR/lib/ld-linux-x86-64.so.2" --list "$DIR/puttyplus" 2>&1 | sed "s|$DIR|.|g" | head -45
echo "=== 关键的两条（应该都指向 ./lib）==="
"$DIR/lib/ld-linux-x86-64.so.2" --list "$DIR/puttyplus" 2>&1 | grep -E "libc\.so|libgtk-4"
echo "=== 还有没有跑到宿主机的库（应该没有）==="
"$DIR/lib/ld-linux-x86-64.so.2" --list "$DIR/puttyplus" 2>&1 | grep -oE "=> /[^ ]+" | grep -v "^=> $DIR" | head -5 || echo "（没有，全部来自包里）"
"""


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True)


def ldd_of(path):
    """返回该 ELF 直接依赖的库文件路径。"""
    out = run(["ldd", str(path)]).stdout
    libs = []
    for line in out.splitlines():
        m = re.match(r"\s*(\S+)\s*=>\s*(/\S+)", line)
        if m:
            libs.append(m.group(2))
            continue
        m2 = re.match(r"\s*(/\S+)\s*\(0x", line)
        if m2:
            libs.append(m2.group(1))
    return libs


def closure(starts):
    seen, stack, order = set(), list(starts), []
    while stack:
        p = stack.pop()
        if p in seen or not os.path.exists(p):
            continue
        seen.add(p)
        order.append(p)
        for d in ldd_of(p):
            if d not in seen:
                stack.append(d)
    return order


def soname_of(path):
    out = run(["readelf", "-d", str(path)]).stdout
    m = re.search(r"\(SONAME\).*\[(.+?)\]", out)
    return m.group(1) if m else os.path.basename(path)


def copy_lib(path, libdir):
    """把库复制进 libdir，用 SONAME 命名（loader 按 SONAME 找）。"""
    son = soname_of(path)
    dst = libdir / son
    if not dst.exists():
        shutil.copy2(os.path.realpath(path), dst)
        os.chmod(dst, 0o755)
    base = os.path.basename(path)
    if base != son and not (libdir / base).exists():
        try:
            (libdir / base).symlink_to(son)
        except OSError:
            pass
    return son


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--binary", default=str(ROOT / "release" / "puttyplus"))
    ap.add_argument("--out", default=str(ROOT / "release" / "green"))
    ap.add_argument("--version", default="")
    args = ap.parse_args()

    binary = Path(args.binary).resolve()
    if not binary.exists():
        sys.exit("找不到主程序：" + str(binary))
    out = Path(args.out).resolve()
    version = args.version
    if not version:
        m = re.search(r'version\s*=\s*"([^"]+)"', (ROOT / "Cargo.toml").read_text())
        version = m.group(1) if m else "0"

    bundle = out / ("puttyplus-green-" + version)
    if bundle.exists():
        shutil.rmtree(bundle)
    libdir = bundle / "lib"
    libdir.mkdir(parents=True)

    print("[1/7] 算依赖闭包（起点 " + binary.name + "）…")
    im_dir = Path("/usr/lib/x86_64-linux-gnu/gtk-4.0/4.0.0/immodules")
    im_mods = sorted(im_dir.glob("*.so")) if im_dir.is_dir() else []
    libs = closure([str(binary)] + [str(m) for m in im_mods])
    libs = [p for p in dict.fromkeys(libs)
            if os.path.exists(p) and "linux-vdso" not in p and not p.startswith(LOADER)]
    print("      共 " + str(len(libs)) + " 个库")

    print("[2/7] 复制库…")
    total = 0
    for p in libs:
        son = copy_lib(p, libdir)
        total += (libdir / son).stat().st_size
    shutil.copy2(os.path.realpath(LOADER), libdir / "ld-linux-x86-64.so.2")
    print("      库体积 " + format(total / 1024 / 1024, ".1f") + " MB")

    print("[3/7] 复制输入法模块与图片解码器…")
    if im_mods:
        dst_dir = libdir / "gtk-4.0" / "4.0.0" / "immodules"
        dst_dir.mkdir(parents=True, exist_ok=True)
        for m in im_mods:
            shutil.copy2(m, dst_dir / m.name)
    px_src = Path("/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders")
    px_dst = libdir / "gdk-pixbuf-2.0" / "2.10.0" / "loaders"
    if px_src.is_dir():
        px_dst.mkdir(parents=True, exist_ok=True)
        for f in px_src.glob("*.so"):
            shutil.copy2(f, px_dst / f.name)
        cache_src = px_src.parent / "loaders.cache"
        if cache_src.exists():
            txt = cache_src.read_text(errors="ignore")
            txt = txt.replace("/usr/lib/x86_64-linux-gnu", str(libdir))
            (px_dst.parent / "loaders.cache").write_text(txt)

    print("[4/7] 复制随包字体与图标（阶段 233）…")
    # ⚠️ **改成用仓库里的随包资源**（不再从打包机找系统装的 Noto/思源黑体）：
    #    - 绿色包与其它包**必须**是同一份字体与图标，否则「跨平台观感一致」白做；
    #    - 打包机装没装 Noto 也不影响产物。
    fonts_dst = bundle / "share" / "fonts"
    fonts_dst.mkdir(parents=True, exist_ok=True)
    ours_fonts = ROOT / "assets" / "fonts"
    if not ours_fonts.is_dir():
        raise SystemExit("仓库里没有 assets/fonts ⇒ 先跑 tools/fetch_fonts.sh")
    for f in sorted(ours_fonts.iterdir()):
        if f.is_file():
            shutil.copy2(f, fonts_dst / f.name)
    # 程序按「exe 同级的 share/puttyplus/{fonts,icons}」找随包资源 ⇒ 放一份在那儿。
    puttyplus_res = bundle / "share" / "puttyplus"
    puttyplus_res.mkdir(parents=True, exist_ok=True)
    shutil.copytree(ROOT / "assets" / "fonts", puttyplus_res / "fonts", dirs_exist_ok=True)
    shutil.copytree(ROOT / "assets" / "icons", puttyplus_res / "icons", dirs_exist_ok=True)

    print("[5/7] 写 fontconfig 配置…")
    etc = bundle / "etc" / "fonts"
    etc.mkdir(parents=True, exist_ok=True)
    (etc / "fonts.conf").write_text(
        '<?xml version="1.0"?>' + chr(10)
        + '<!DOCTYPE fontconfig SYSTEM "fonts.dtd">' + chr(10)
        + "<fontconfig>" + chr(10)
        + "  <!-- 先吃宿主机的字体 -->" + chr(10)
        + '  <include ignore_missing="yes">/etc/fonts/fonts.conf</include>' + chr(10)
        + "  <!-- 再加打包自带的中文字体 -->" + chr(10)
        + "  <dir>" + str(fonts_dst) + "</dir>" + chr(10)
        + "  <!-- 以及程序自己认的那份（share/puttyplus/fonts） -->" + chr(10)
        + "  <dir>" + str(bundle / "share" / "puttyplus" / "fonts") + "</dir>" + chr(10)
        + "</fontconfig>" + chr(10)
    )

    print("[6/7] 写主程序与启动脚本…")
    shutil.copy2(binary, bundle / "puttyplus")
    os.chmod(bundle / "puttyplus", 0o755)
    (bundle / "run.sh").write_text(LAUNCHER_SH)
    os.chmod(bundle / "run.sh", 0o755)
    (bundle / "check.sh").write_text(CHECK_SH)
    os.chmod(bundle / "check.sh", 0o755)

    size_mb = sum(f.stat().st_size for f in bundle.rglob("*") if f.is_file()) / 1024 / 1024
    (bundle / "README.txt").write_text(
        "PuTTYPlus " + version + " 绿色包（自带 glibc + GTK4 运行库）" + chr(10)
        + "================================================" + chr(10) + chr(10)
        + "用法：" + chr(10)
        + "  ./run.sh                 启动图形界面" + chr(10)
        + "  ./check.sh               在本机自检（看依赖是否都来自包里）" + chr(10) + chr(10)
        + "要求：" + chr(10)
        + "  * Linux x86-64，内核 >= 4.x（只要内核，不要 glibc / GTK4）" + chr(10)
        + "  * 有 X11 显示环境（DISPLAY 可用）" + chr(10)
        + "  * 磁盘：解包后约 " + format(size_mb, ".0f") + " MB" + chr(10) + chr(10)
        + "配置与数据仍放在 ~/.config/puttyplus/（宿主机的家目录里）" + chr(10)
    )

    print("[7/7] 打包 tar.gz…")
    tar_path = out / ("puttyplus-green-" + version + ".tar.gz")
    tar_path.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(tar_path, "w:gz") as tf:
        tf.add(bundle, arcname=bundle.name)
    print("完成：" + str(tar_path) + "（" + format(tar_path.stat().st_size / 1024 / 1024, ".1f") + " MB）")
    print("      解包目录 " + str(bundle))


if __name__ == "__main__":
    main()

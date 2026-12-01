#!/usr/bin/env python3
"""算「依赖图」的哈希（**不含本包自己的版本号**）⇒ 拿来当 CI 的缓存键。

为什么要有这个（2026-12-01）：

- 原来的缓存键是 `hashFiles('Cargo.lock')` ⇒ **每次发版改版本号，
  Cargo.lock 就变 ⇒ 整份缓存作废** ⇒ 每次发版都是「全冷编译」
  （重下 ~400 个 crate ＋ 全量重建）⇒ 又慢又容易在网络上翻车；
- 实测：v0.9.8 发版那笔（`ca1e9ed`）只改了 `Cargo.lock` 里本包的
  `version = "0.9.7"` → `"0.9.8"` ⇒ **依赖一个都没动** ⇒ 那次全冷
  完全没有必要；
- ⇒ 这里只取「**除本包以外**的所有包」的 (名字, 版本, 来源)：
    · 改**依赖** ⇒ 哈希变 ⇒ 缓存失效（正确）；
    · 只改**本包版本号** ⇒ 哈希不变 ⇒ 缓存继续命中（正是我们要的）。

用法：`python3 tools/dep_cache_key.py` ⇒ 打印一行 sha256（64 个十六进制）。
"""
import hashlib
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOCK = ROOT / "Cargo.lock"
PKG = "puttyplus"


def parse_lock(text):
    """极简 TOML 读取：只要 [[package]] 块里的 name / version / source。

    不用 tomllib ⇒ 老一点的 python3 也能跑（CI 的 Debian trixie 是 3.13，
    但本机可能更老）。
    """
    pkgs = []
    cur = None
    for raw in text.splitlines():
        line = raw.strip()
        if line == "[[package]]":
            cur = {}
            pkgs.append(cur)
            continue
        if cur is None:
            continue
        m = re.match(r'^(name|version|source)\s*=\s*"(.*)"$', line)
        if m:
            cur[m.group(1)] = m.group(2)
            continue
        if line.startswith("["):
            # 进入别的段（本块结束）
            cur = None
    return pkgs


def main():
    if not LOCK.exists():
        print("dep_cache_key: 找不到 Cargo.lock", file=sys.stderr)
        return 1
    pkgs = parse_lock(LOCK.read_text(encoding="utf-8"))
    deps = sorted(
        (p.get("name", ""), p.get("version", ""), p.get("source", ""))
        for p in pkgs
        if p.get("name") != PKG
    )
    if not deps:
        print("dep_cache_key: 一个依赖都没解析出来（Cargo.lock 格式变了？）", file=sys.stderr)
        return 1
    blob = "\n".join("|".join(d) for d in deps)
    print(hashlib.sha256(blob.encode("utf-8")).hexdigest())
    return 0


if __name__ == "__main__":
    sys.exit(main())

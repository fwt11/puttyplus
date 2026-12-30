# 随仓库带的 **构建期**依赖（zig 包）

## 这里放的是什么

`aro-0.0.0-JSD1QtuBNwCASyBtNF3pqTl_W3oAJQGEVyFAtrBSE_Pa.tar.gz` —— ghostty 的
`translate_c` 包依赖的 **aro**（codeberg 上的 `ziglang/arocc`），**zig 自己从 git 树
打出来的 tarball**（内容确定 ⇒ 哈希确定）。

它**不进最终安装包**，只是给 CI 用的 ⇒ 所以放这儿，不放 `assets/`。

## 为什么放在仓库里（2026-12-30）

CI 的 runner 侧**连不上 codeberg**（本机连得上 ⇒ 不是代码的问题）⇒ zig 去拉这个
依赖时报（CI 日志原文）：

```
zig-pkg/translate_c-2.0.0-Q_BUWltOBwBYABF84EUL208pIFeUIwbBs29FmVBaafN5/build.zig.zon:12:20:
  error: unable to discover remote git server capabilities: ProtocolError
    .url = "git+https://codeberg.org/ziglang/arocc#d0c8c4d9c55daa7ef6e40cf0f630a5b5e900989b",
```

⇒ **arm64 与 Windows 两条发版腿全挂**（v0.9.25 第一次发版就是这样）⇒ 建 Release
那个 job 被跳过 ⇒ GitHub 上**没有** Release。

⇒ 改成：CI 把这个包**放进 zig 的全局缓存**（`$ZIG_GLOBAL_CACHE_DIR/p/`）⇒ zig
直接命中缓存、**不再联网** ⇒ codeberg 挂不挂都无所谓。

⚠️ 这跟 `assets/fonts` / `assets/icons` 一样是「**随包带**」的路子，只是它是
**构建期**依赖。

⚠️ **是全局缓存，不是 `--cache-dir`**：ghostty 的 build.rs 传给 zig 的
`--cache-dir` 是**本地缓存**（中间产物）；下好的**依赖包**放在**全局缓存**里
⇒ 要设的环境变量是 `ZIG_GLOBAL_CACHE_DIR`。

⚠️ **aro 是整条依赖链里唯一的 codeberg 地址**：ghostty 树里其它包都在
`deps.files.ghostty.org`（CI 日志证实 translate_c 就是从那儿正常下下来的）⇒
所以**只带 aro 一个包**就够了。

## 怎么刷新（ghostty 升级 ⇒ 哈希变了 ⇒ 这个包也得换）

1. 本地跑一次 `cargo build --release`（zig 会把依赖下到 `~/.cache/zig/p/`）；
2. 把 `~/.cache/zig/p/` 里**从 codeberg 来的那个 tar.gz** 拷进本目录；
3. 核对哈希声明：aro 的 `.hash` 写在 **translate_c 包自己的** `build.zig.zon` 里
   （不是 ghostty 树里）⇒ 查 `~/.cache/zig/p/translate_c-*.tar.gz` 里的
   `build.zig.zon`；
4. 文件名必须**逐字**是 `aro-<版本>-<哈希>.tar.gz`（zig 按这个名字找缓存）。

## 怎么验证「缓存确实生效」（本地，30 秒）

把依赖的 URL 指向一个**不可达域名**，构建**仍然成功** ⇒ 说明它根本没联网：

```bash
mkdir -p /tmp/zt/p && cp vendor/zig/aro-*.tar.gz /tmp/zt/p/
# 在一个临时包里依赖 aro，.url 故意写成 git+https://codeberg.invalid/...
# .hash 仍填真哈希，然后：
ZIG_GLOBAL_CACHE_DIR=/tmp/zt zig build
```

## 许可证

aro 是 **MIT**（Copyright 2021 Veikka Tuominen）⇒ 许可证原文就在 tarball 里
（`LICENSE` / `LICENSE-UNICODE`）。

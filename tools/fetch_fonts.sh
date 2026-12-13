#!/bin/bash
# 把随包字体从上游抓下来（**可重入**：断了就续传）。
#
# ⚠️ **为什么用 jsDelivr 镜像**：直连 raw.githubusercontent.com 传 16MB 的
#   OTF 实测能卡十几分钟（2026-12-13 实测：16 分钟 0 字节）；
#   同一个文件走 `cdn.jsdelivr.net/gh/<repo>@<ref>/<path>` 只要 3 秒。
#   ⇒ 优先 jsDelivr，失败再回落到直连。
#
# 用法：bash tools/fetch_fonts.sh
set -u
cd "$(dirname "$0")/.." || exit 2
DEST="assets/fonts"
mkdir -p "$DEST"

# ① 拉丁字体（notofonts.github.io 的 notofonts 仓库）
L_JS="https://cdn.jsdelivr.net/gh/notofonts/notofonts.github.io@main/fonts"
L_RAW="https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/fonts"
# ② 汉字字体（noto-cjk 的独立 OTF）
C_JS="https://cdn.jsdelivr.net/gh/notofonts/noto-cjk@main/Sans/OTF/SimplifiedChinese"
C_RAW="https://raw.githubusercontent.com/notofonts/noto-cjk/main/Sans/OTF/SimplifiedChinese"

fetch() { # $1=jsDelivr 地址 $2=直连地址 $3=落盘名
  local js="$1" raw="$2" out="$3" attempt=0
  while [ $attempt -lt 6 ]; do
    attempt=$((attempt + 1))
    if [ -s "$DEST/$out" ]; then
      local want have
      want=$(curl -fsSLI "$js" 2>/dev/null | tr -d '\r' | awk 'tolower($1)=="content-length:"{print $2}' | tail -1)
      have=$(stat -c%s "$DEST/$out" 2>/dev/null || echo 0)
      if [ -n "$want" ] && [ "$want" = "$have" ]; then
        echo "[ OK ] $out（已是最新，$have 字节）"
        return 0
      fi
    fi
    echo "[try $attempt] $out …"
    if curl -fL --connect-timeout 20 --max-time 300 --retry 2 --retry-delay 3 \
        --retry-all-errors -C - "$js" -o "$DEST/$out" 2>/dev/null; then
      echo "[ OK ] $out（$(( $(stat -c%s "$DEST/$out") / 1024 )) KB）"
      return 0
    fi
    echo "[warn] $out（jsDelivr）没成，改走直连"
    if curl -fL --connect-timeout 20 --max-time 600 --retry 2 --retry-delay 3 \
        --retry-all-errors -C - "$raw" -o "$DEST/$out" 2>/dev/null; then
      echo "[ OK ] $out（直连，$(( $(stat -c%s "$DEST/$out") / 1024 )) KB）"
      return 0
    fi
    echo "[warn] $out 第 $attempt 次没成，重试"
  done
  echo "[FAIL] $out 下载不下来"
  return 1
}

rc=0
fetch "$L_JS/NotoSans/hinted/ttf/NotoSans-Regular.ttf"       "$L_RAW/NotoSans/hinted/ttf/NotoSans-Regular.ttf"       NotoSans-Regular.ttf       || rc=1
fetch "$L_JS/NotoSans/hinted/ttf/NotoSans-Bold.ttf"          "$L_RAW/NotoSans/hinted/ttf/NotoSans-Bold.ttf"          NotoSans-Bold.ttf          || rc=1
fetch "$L_JS/NotoSansMono/hinted/ttf/NotoSansMono-Regular.ttf" "$L_RAW/NotoSansMono/hinted/ttf/NotoSansMono-Regular.ttf" NotoSansMono-Regular.ttf || rc=1
fetch "$L_JS/NotoSansMono/hinted/ttf/NotoSansMono-Bold.ttf"   "$L_RAW/NotoSansMono/hinted/ttf/NotoSansMono-Bold.ttf"   NotoSansMono-Bold.ttf    || rc=1
fetch "$C_JS/NotoSansCJKsc-Regular.otf"                       "$C_RAW/NotoSansCJKsc-Regular.otf"                       NotoSansCJKsc-Regular.otf || rc=1
fetch "$C_JS/NotoSansCJKsc-Bold.otf"                          "$C_RAW/NotoSansCJKsc-Bold.otf"                          NotoSansCJKsc-Bold.otf    || rc=1
fetch "https://cdn.jsdelivr.net/gh/notofonts/notofonts.github.io@main/LICENSE" \
      "https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/LICENSE" OFL.txt || rc=1

ls -la "$DEST"
exit $rc

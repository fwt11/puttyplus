#!/usr/bin/env bash
# 阶段 216：**真实环境**的「中文细笔画」检查。
#
# ⚠️ **必须在真实显示 + 真实字体下跑**（用户 2026-12-03 明确要求）：
#    这类 bug（hinting 把 1px 的中文细横画抹掉）在 xvfb 里测不出来，
#    而且**测布局也没用**（控件加高到 40px 渲染一模一样）。
#
# 用法：
#   DISPLAY=:0 bash tools/cjk_stroke_check.sh
#
# 负面对照（证明这个检查真的抓得住）：
#   PUTTYPLUS_CJK_HINTING=keep DISPLAY=:0 bash tools/cjk_stroke_check.sh
#   => 应当**失败**（保留系统的 hinting => 底横被抹掉）
set -u
cd "$(dirname "$0")/.."

export DISPLAY="${DISPLAY:-:0}"
OUT="${PP_CJK_SHOT:-/tmp/pp_cjk_probe.png}"
LOG="${PP_CJK_LOG:-/tmp/pp_cjk_probe.log}"

command -v wmctrl >/dev/null || { echo "缺 wmctrl"; exit 2; }
command -v import >/dev/null || { echo "缺 ImageMagick 的 import"; exit 2; }
command -v xdotool >/dev/null || { echo "缺 xdotool"; exit 2; }

# 默认特性（ghostty 后端）要 Zig；本机装在 mise 下面 => 顺手指一下。
if [ -x "$HOME/.local/share/mise/installs/zig/0.17.1/zig" ]; then
  export ZIG="$HOME/.local/share/mise/installs/zig/0.17.1/zig"
fi

echo "== 构建探针 =="
if ! cargo build --locked --example cjk_stroke_probe > /tmp/pp_cjk_build.log 2>&1; then
  echo 构建失败：; tail -30 /tmp/pp_cjk_build.log; exit 2
fi

echo "== 起探针（DISPLAY=$DISPLAY）=="
./target/debug/examples/cjk_stroke_probe > "$LOG" 2>&1 &
PROBE_PID=$!
cleanup() {
  kill "$PROBE_PID" 2>/dev/null
  wait "$PROBE_PID" 2>/dev/null
}
trap cleanup EXIT

for _ in $(seq 1 40); do
  grep -q PROBE-READY "$LOG" 2>/dev/null && break
  sleep 0.5
done
if ! grep -q PROBE-READY "$LOG" 2>/dev/null; then
  echo "探针没起来："; tail -20 "$LOG"; exit 2
fi

WIN=$(wmctrl -l | awk '/PP-CJK-STROKE-PROBE/ {print $1; exit}')
if [ -z "$WIN" ]; then
  echo "找不到探针窗口"; exit 2
fi
echo "== 截图（窗口 $WIN）=="
xdotool windowactivate "$WIN" 2>/dev/null
sleep 1.5
import -window "$WIN" "$OUT" || { echo "截图失败"; exit 2; }

python3 tools/cjk_stroke_check.py "$OUT" "$LOG"
RC=$?
echo "截图留在：$OUT"
exit $RC

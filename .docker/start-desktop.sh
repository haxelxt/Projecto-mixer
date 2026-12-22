#!/usr/bin/env bash
set -euo pipefail

export DISPLAY="${DISPLAY:-:99}"
SCREEN_W="${SCREEN_WIDTH:-1440}"
SCREEN_H="${SCREEN_HEIGHT:-900}"
SCREEN_D="${SCREEN_DEPTH:-24}"

rm -f "/tmp/.X${DISPLAY#:}-lock"

Xvfb "${DISPLAY}" -screen 0 "${SCREEN_W}x${SCREEN_H}x${SCREEN_D}" -ac +extension GLX +render -noreset &
XVFB_PID=$!

for _ in $(seq 1 30); do
  if xdpyinfo -display "${DISPLAY}" >/dev/null 2>&1; then
    break
  fi
  sleep 0.2
done

openbox &
x11vnc -display "${DISPLAY}" -forever -shared -nopw -rfbport 5900 -quiet &
websockify --web=/usr/share/novnc/ 6080 localhost:5900 &

echo "=================================================="
echo " AutoEQ Container Desktop ready via noVNC:"
echo "   http://localhost:6080/vnc.html"
echo " Run tests:  docker compose exec autoeq-dev cargo test --workspace"
echo " Run GUI:    docker compose exec autoeq-dev cargo run -p autoeq"
echo "=================================================="

if [[ "${AUTOEQ_AUTORUN:-0}" == "1" ]]; then
  cd /workspace
  cargo run -p autoeq &
fi

wait "${XVFB_PID}"

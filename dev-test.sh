#!/usr/bin/env bash
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

PID_FILE="/tmp/peercomm-dev-test.pids"
LOG_DIR="/tmp/peercomm-logs"
mkdir -p "$LOG_DIR"

kill_tree() {
  local pid=$1
  local children
  children=$(pgrep -P "$pid" 2>/dev/null || true)
  for child in $children; do
    kill_tree "$child"
  done
  kill -TERM "$pid" 2>/dev/null || true
  sleep 0.5
  kill -KILL "$pid" 2>/dev/null || true
}

cleanup() {
  cd "$SCRIPT_DIR"
  echo ""
  echo "🛑 Shutting down all processes..."
  if [ -f "$PID_FILE" ]; then
    while IFS= read -r pid; do
      [ -n "$pid" ] && kill_tree "$pid" 2>/dev/null || true
    done < "$PID_FILE"
    rm -f "$PID_FILE"
  fi
  rm -f apps/peercomm-app/src-tauri/tauri.conf.2.json
  echo "✅ All stopped"
  exit 0
}

trap cleanup INT TERM EXIT

MISSING_DEPS=""

if ! command -v cargo &>/dev/null; then
  MISSING_DEPS="$MISSING_DEPS cargo"
fi

if ! command -v node &>/dev/null; then
  MISSING_DEPS="$MISSING_DEPS node"
fi

if ! command -v npm &>/dev/null; then
  MISSING_DEPS="$MISSING_DEPS npm"
fi

if [ -n "$MISSING_DEPS" ]; then
  echo "❌ Missing dependencies:$MISSING_DEPS"
  echo "   Please install them before running this script."
  exit 1
fi

if [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
  echo "❌ No GUI display detected (DISPLAY and WAYLAND_DISPLAY are unset)."
  echo "   Tauri desktop apps require a graphical session."
  echo "   You can still test the signaling server alone with: cargo run -p peercomm-server"
  exit 1
fi

echo "🔍 Checking Tauri system dependencies..."
TAURI_MISSING=""
if ! pkg-config --exists javascriptcoregtk-4.1 2>/dev/null; then
  TAURI_MISSING="$TAURI_MISSING libjavascriptcoregtk-4.1-dev"
fi
if ! pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
  TAURI_MISSING="$TAURI_MISSING libwebkit2gtk-4.1-dev"
fi
if ! command -v pkg-config &>/dev/null; then
  TAURI_MISSING="$TAURI_MISSING pkg-config"
fi

if [ -n "$TAURI_MISSING" ]; then
  echo "❌ Missing Tauri system libraries:$TAURI_MISSING"
  echo ""
  echo "   Install them with:"
  echo "   sudo apt-get update"
  echo "   sudo apt-get install -y$TAURI_MISSING build-essential libssl-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev file"
  echo ""
  echo "   After installing, re-run this script."
  exit 1
fi

echo "✅ All system dependencies satisfied"

if pgrep -f "peercomm-server" >/dev/null 2>&1 || pgrep -f "tauri dev" >/dev/null 2>&1; then
  echo "⚠️  Existing peercomm processes detected. Stopping them first..."
  pkill -f "peercomm-server" 2>/dev/null || true
  pkill -f "tauri dev" 2>/dev/null || true
  sleep 2
fi

: > "$PID_FILE"

echo "🔧 Building and starting signaling server..."
RUST_LOG=info cargo run -p peercomm-server > "$LOG_DIR/server.log" 2>&1 &
SERVER_PID=$!
echo "$SERVER_PID" >> "$PID_FILE"

echo "⏳ Waiting for server to open port 3000..."
SERVER_READY=0
for i in $(seq 1 60); do
  if nc -z localhost 3000 2>/dev/null; then
    SERVER_READY=1
    echo "✅ Server ready on ws://localhost:3000/ws"
    break
  fi
  sleep 1
done

if [ "$SERVER_READY" -eq 0 ]; then
  echo "❌ Server failed to start within 60s."
  echo "   Log: $LOG_DIR/server.log"
  tail -20 "$LOG_DIR/server.log"
  exit 1
fi

if [ ! -d "apps/peercomm-app/node_modules" ]; then
  echo "📦 Installing frontend dependencies..."
  cd apps/peercomm-app
  npm install > "$LOG_DIR/npm-install.log" 2>&1
  if [ $? -ne 0 ]; then
    echo "❌ npm install failed. Check $LOG_DIR/npm-install.log"
    exit 1
  fi
  cd "$SCRIPT_DIR"
fi

cd apps/peercomm-app

export VITE_PEERCOMM_TEST_ROOM="devtest-$(date +%s)"
echo "🔑 Auto-join test room ID: $VITE_PEERCOMM_TEST_ROOM"

echo "🚀 Starting PeerComm app (window 1) on default port..."
npm run tauri dev > "$LOG_DIR/app1.log" 2>&1 &
APP1_PID=$!
echo "$APP1_PID" >> "$PID_FILE"

sleep 15

echo "🚀 Starting PeerComm app (window 2) on port 5174 with separate build dir..."

cat > src-tauri/tauri.conf.2.json << 'JSONEOF'
{
  "$schema": "https://schema.tauri.app/config/2",
  "productName": "PeerComm-2",
  "version": "0.1.0",
  "identifier": "com.peercomm.app2",
  "build": {
    "frontendDist": "../dist",
    "devUrl": "http://localhost:5174",
    "beforeDevCommand": "npx vite --port 5174 --strictPort",
    "beforeBuildCommand": "npm run build"
  },
  "app": {
    "windows": [
      {
        "title": "PeerComm-2",
        "width": 800,
        "height": 600,
        "resizable": true,
        "fullscreen": false
      }
    ],
    "security": {
      "csp": null
    }
  },
  "bundle": {
    "active": true,
    "targets": "all",
    "icon": [
      "icons/32x32.png",
      "icons/128x128.png",
      "icons/128x128@2x.png",
      "icons/icon.icns",
      "icons/icon.ico"
    ],
    "android": {
      "debugApplicationIdSuffix": ".debug"
    }
  }
}
JSONEOF

npx tauri dev --config src-tauri/tauri.conf.2.json -- --target-dir /tmp/peercomm-target-2 > "$LOG_DIR/app2.log" 2>&1 &
APP2_PID=$!
echo "$APP2_PID" >> "$PID_FILE"

echo ""
echo "========================================"
echo "  ✅ All processes started!"
echo ""
echo "  Server: ws://localhost:3000/ws"
echo "  Logs:"
echo "    Server: $LOG_DIR/server.log"
echo "    App 1:  $LOG_DIR/app1.log  (default port)"
echo "    App 2:  $LOG_DIR/app2.log  (port 5174, separate target dir)"
echo ""
echo "  Press Ctrl+C to stop everything"
echo "========================================"

wait

#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT_DIR="$(dirname "$SCRIPT_DIR")"
PLUGIN_DIR="$ROOT_DIR/plugins/com.orbit.testing"
ENGINE_DIR="$PLUGIN_DIR/engine"
WEB_DIR="$PLUGIN_DIR/web"
INSTALL=0

if [ "${1:-}" = "--install" ]; then
  INSTALL=1
fi

echo "==> Building orbit-testing-engine (release)..."
cargo build --release --manifest-path "$ENGINE_DIR/Cargo.toml"
mkdir -p "$PLUGIN_DIR/bin"
cp "$ENGINE_DIR/target/release/orbit-testing-engine" "$PLUGIN_DIR/bin/orbit-testing-engine"
chmod +x "$PLUGIN_DIR/bin/orbit-testing-engine"

echo "==> Building com.orbit.testing WebView UI..."
if [ ! -d "$WEB_DIR/node_modules" ]; then
  npm --prefix "$WEB_DIR" install
fi
npm --prefix "$WEB_DIR" run build

if [ "$INSTALL" = "1" ]; then
  DEST_DIR="$HOME/Library/Application Support/orbit/plugins/com.orbit.testing"
  echo "==> Installing plugin to $DEST_DIR..."
  mkdir -p "$DEST_DIR"
  rm -rf "$DEST_DIR/bin" "$DEST_DIR/ui"
  cp "$PLUGIN_DIR/manifest.yaml" "$DEST_DIR/manifest.yaml"
  cp -R "$PLUGIN_DIR/bin" "$DEST_DIR/bin"
  cp -R "$PLUGIN_DIR/ui" "$DEST_DIR/ui"
  chmod +x "$DEST_DIR/bin/orbit-testing-engine"
  pkill -f "$DEST_DIR/bin/orbit-testing-engine" 2>/dev/null || true
fi

echo "==> Done!"

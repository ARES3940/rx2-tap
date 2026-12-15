#!/bin/sh
# Install rx2-tap (rx2api-rs) on a Linux SBC/host (aarch64 or x86_64, musl static binary).
# Layouts supported:
#   1. Release zip:  install.sh + bin/rx2api-rs-<arch> side by side
#   2. Source repo:  deploy/install.sh, binary at ../rx2api-rs/target/<target>/release/rx2api-rs
#   3. Override:     RX2_BIN=/path/to/binary sh install.sh
# Run as root:  sudo sh install.sh
set -eu

SRC_DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"

case "$ARCH" in
  aarch64|arm64) MUSL_BIN="rx2api-rs-aarch64"; TARGET="aarch64-unknown-linux-musl" ;;
  x86_64|amd64)  MUSL_BIN="rx2api-rs-x86_64";  TARGET="x86_64-unknown-linux-musl" ;;
  *) echo "Unsupported arch: $ARCH" >&2; exit 1 ;;
esac

BIN=""
if [ -n "${RX2_BIN:-}" ] && [ -x "${RX2_BIN:-}" ]; then
  BIN="$RX2_BIN"
elif [ -x "$SRC_DIR/bin/$MUSL_BIN" ]; then
  BIN="$SRC_DIR/bin/$MUSL_BIN"
elif [ -x "$SRC_DIR/$MUSL_BIN" ]; then
  BIN="$SRC_DIR/$MUSL_BIN"
elif [ -x "$SRC_DIR/../rx2api-rs/target/$TARGET/release/rx2api-rs" ]; then
  BIN="$SRC_DIR/../rx2api-rs/target/$TARGET/release/rx2api-rs"
fi

if [ -z "$BIN" ] || [ ! -x "$BIN" ]; then
  echo "No binary found for $ARCH. Download the release zip (RX2-tap host package) or build first:" >&2
  echo "  cargo zigbuild --release --target $TARGET" >&2
  echo "or set RX2_BIN=/path/to/rx2api-rs" >&2
  exit 1
fi

# System user (no login shell)
if ! id rx2api >/dev/null 2>&1; then
  useradd --system --no-create-home --shell /usr/sbin/nologin rx2api
fi

install -d -m 0755 /opt/rx2api
install -m 0755 "$BIN" /opt/rx2api/rx2api-rs
chown rx2api:rx2api /opt/rx2api/rx2api-rs

# Env file: never overwrite an existing one (contains secrets)
if [ ! -f /etc/rx2api.env ]; then
  install -m 0600 "$SRC_DIR/rx2api.env.example" /etc/rx2api.env
  echo "Created /etc/rx2api.env from template — EDIT it (RX2_PASS exact, no trailing space; RX2_API_TOKEN via: openssl rand -hex 32) before starting."
else
  chmod 0600 /etc/rx2api.env
  echo "Kept existing /etc/rx2api.env"
fi

install -m 0644 "$SRC_DIR/rx2api.service" /etc/systemd/system/rx2api.service

systemctl daemon-reload
systemctl enable rx2api.service
echo "Installed. Next:"
echo "  1) Edit /etc/rx2api.env"
echo "  2) systemctl start rx2api"
echo "  3) curl http://127.0.0.1:8081/health"
echo "  4) curl -H \"Authorization: Bearer <token>\" http://<host>:8081/clients"

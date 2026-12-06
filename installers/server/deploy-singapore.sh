#!/usr/bin/env bash
set -euo pipefail

# Deploy fastdesk-server to Singapore VPS (non-destructive; binds only :3340 Relay & :3341 Rendezvous).
# Prerequisite on AWS Lightsail Console -> Networking -> IPv4 Firewall:
#   Allow TCP 3340 (Relay) and TCP 3341 (Rendezvous).
# Usage:
#   VPS_HOST=ubuntu@52.220.1.233 VPS_KEY=~/.ssh/LightsailDefaultKey-ap-southeast-1.pem bash deploy-singapore.sh

ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
VPS_HOST="${VPS_HOST:-ubuntu@52.220.1.233}"
VPS_KEY="${VPS_KEY:-$HOME/.ssh/LightsailDefaultKey-ap-southeast-1.pem}"
SSH_OPTS="-o ConnectTimeout=5 -i $VPS_KEY"

echo "[1/3] Checking Linux binary build (x86_64-unknown-linux-musl or native remote build)..."
if rustup target list --installed | grep -q x86_64-unknown-linux-musl && command -v x86_64-linux-musl-gcc >/dev/null 2>&1; then
  cd "$ROOT_DIR"
  cargo build --release -p fastdesk-relay-server --target x86_64-unknown-linux-musl
  LOCAL_BIN="$ROOT_DIR/target/x86_64-unknown-linux-musl/release/fastdesk-server"
else
  echo "Cross-compiler x86_64-linux-musl-gcc not found locally; uploading source tarball for server-side release build (or pass PREBUILT_BIN=/path/to/fastdesk-server)."
  LOCAL_BIN="${PREBUILT_BIN:-}"
fi

echo "[2/3] Preparing /etc/fastdesk and systemd unit on $VPS_HOST..."
ssh $SSH_OPTS "$VPS_HOST" "sudo mkdir -p /etc/fastdesk /usr/local/bin"

if [ -n "$LOCAL_BIN" ] && [ -f "$LOCAL_BIN" ]; then
  scp $SSH_OPTS "$LOCAL_BIN" "$VPS_HOST:/tmp/fastdesk-server"
  ssh $SSH_OPTS "$VPS_HOST" "sudo mv /tmp/fastdesk-server /usr/local/bin/fastdesk-server && sudo chmod +x /usr/local/bin/fastdesk-server"
else
  tar --exclude target --exclude node_modules --exclude .git -czf /tmp/fastdesk-src.tar.gz -C "$ROOT_DIR" Cargo.toml crates/proto crates/relay-server crates/p2p crates/transport crates/input-map crates/clipboard
  scp $SSH_OPTS /tmp/fastdesk-src.tar.gz "$VPS_HOST:/tmp/fastdesk-src.tar.gz"
  ssh $SSH_OPTS "$VPS_HOST" "mkdir -p ~/fastdesk-build && tar -xzf /tmp/fastdesk-src.tar.gz -C ~/fastdesk-build && cd ~/fastdesk-build && cargo build --release -p fastdesk-relay-server && sudo cp target/release/fastdesk-server /usr/local/bin/fastdesk-server && sudo chmod +x /usr/local/bin/fastdesk-server"
fi

scp $SSH_OPTS "$ROOT_DIR/installers/server/fastdesk-server.toml.example" "$VPS_HOST:/tmp/fastdesk-server.toml.example"
ssh $SSH_OPTS "$VPS_HOST" "
if [ ! -f /etc/fastdesk/server.toml ]; then
  sudo mv /tmp/fastdesk-server.toml.example /etc/fastdesk/server.toml
else
  sudo mv /tmp/fastdesk-server.toml.example /etc/fastdesk/server.toml.example
fi

sudo tee /etc/systemd/system/fastdesk-server.service >/dev/null << 'UNIT'
[Unit]
Description=FastDesk Zero-Knowledge Rendezvous & iroh Relay
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/local/bin/fastdesk-server --config /etc/fastdesk/server.toml
Restart=always
RestartSec=3
MemoryMax=128M
TasksMax=64

[Install]
WantedBy=multi-user.target
UNIT

sudo systemctl daemon-reload
sudo systemctl enable --now fastdesk-server
sudo systemctl status fastdesk-server --no-pager | head -12
"

echo "[3/3] Health probe..."
curl -s --max-time 5 "http://${VPS_HOST#*@}:3341/health" || echo "NOTE: If timed out, open TCP 3340 & 3341 in AWS Lightsail firewall!"

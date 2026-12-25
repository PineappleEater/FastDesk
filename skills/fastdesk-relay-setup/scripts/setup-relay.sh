#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
SKILL_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
TMPL_FILE="$SKILL_DIR/templates/server.toml.tmpl"

HOST=""
SSH_KEY=""
PORT_RELAY="3340"
PORT_RV="3341"
DOMAIN=""
REGION="custom"
QUOTA_GB="50"
MAX_MBPS="25"
REQUIRE_TOKEN="false"
ACCESS_TOKEN=""
LOCAL_BIN=""
REPO_OWNER="PineappleEater"
UNINSTALL="false"

usage() {
  cat << 'EOF'
Usage: setup-relay.sh --host user@ip [options]
  --host <user@ip>          Target VPS SSH destination (required)
  --key <path>              SSH private key file
  --port-relay <port>       Relay listen port (default: 3340)
  --port-rv <port>          Rendezvous listen port (default: 3341)
  --domain <domain>         Optional HTTPS domain (generates https:// URLs)
  --region <label>          Region label (default: custom)
  --quota-gb <gb>           Monthly relay GB cap per token (default: 50)
  --max-mbps <mbps>         Per-client relay bandwidth cap Mbps (default: 25)
  --require-token <bool>    true|false (default: false)
  --token <str>             Explicit access token when --require-token true
  --bin <path>              Path to prebuilt Linux fastdesk-server binary
  --uninstall               Remove fastdesk-server service, binary, and config
EOF
  exit 1
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --host) HOST="$2"; shift 2 ;;
    --key) SSH_KEY="$2"; shift 2 ;;
    --port-relay) PORT_RELAY="$2"; shift 2 ;;
    --port-rv) PORT_RV="$2"; shift 2 ;;
    --domain) DOMAIN="$2"; shift 2 ;;
    --region) REGION="$2"; shift 2 ;;
    --quota-gb) QUOTA_GB="$2"; shift 2 ;;
    --max-mbps) MAX_MBPS="$2"; shift 2 ;;
    --require-token) REQUIRE_TOKEN="$2"; shift 2 ;;
    --token) ACCESS_TOKEN="$2"; shift 2 ;;
    --bin) LOCAL_BIN="$2"; shift 2 ;;
    --uninstall) UNINSTALL="true"; shift ;;
    -h|--help) usage ;;
    *) echo "Unknown flag: $1"; usage ;;
  esac
done

[[ -n "$HOST" ]] || usage

SSH_ARGS=(-o ConnectTimeout=5 -o BatchMode=yes)
SCP_ARGS=(-o ConnectTimeout=5 -o BatchMode=yes)
if [[ -n "$SSH_KEY" ]]; then
  SSH_ARGS+=(-i "$SSH_KEY")
  SCP_ARGS+=(-i "$SSH_KEY")
fi

if [[ "$UNINSTALL" == "true" ]]; then
  echo "[uninstall] Stopping and removing fastdesk-server on $HOST..."
  ssh "${SSH_ARGS[@]}" "$HOST" "
    sudo systemctl disable --now fastdesk-server >/dev/null 2>&1 || true
    sudo rm -f /etc/systemd/system/fastdesk-server.service
    sudo systemctl daemon-reload || true
    sudo rm -f /usr/local/bin/fastdesk-server
    sudo rm -rf /etc/fastdesk
    echo 'UNINSTALLED_OK'
  "
  exit 0
fi

echo "[1/5] Running read-only preflight on $HOST..."
PREFLIGHT="$(ssh "${SSH_ARGS[@]}" "$HOST" "
  ARCH=\$(uname -m)
  RAM_MB=\$(free -m | awk '/Mem:/ {print \$2}')
  echo \"ARCH=\$ARCH RAM_MB=\$RAM_MB\"
  if (ss -ltnup 2>/dev/null || netstat -lntu) | grep -E \":(${PORT_RELAY}|${PORT_RV})\\b\" >/dev/null 2>&1; then
    if ! systemctl is-active --quiet fastdesk-server 2>/dev/null; then
      echo 'PORT_CONFLICT=1'
      exit 0
    fi
  fi
  echo 'PORT_CONFLICT=0'
")"
echo "$PREFLIGHT"
if echo "$PREFLIGHT" | grep -q "PORT_CONFLICT=1"; then
  echo "ERROR: Port $PORT_RELAY or $PORT_RV is already occupied by another process! Pass --port-relay / --port-rv to use free ports."
  exit 1
fi
REMOTE_ARCH="$(echo "$PREFLIGHT" | sed -n 's/.*ARCH=\([^ ]*\).*/\1/p')"
REMOTE_RAM="$(echo "$PREFLIGHT" | sed -n 's/.*RAM_MB=\([0-9]*\).*/\1/p')"

echo "[2/5] Preparing Linux fastdesk-server binary (arch=${REMOTE_ARCH:-x86_64})..."
TMP_BIN="/tmp/fastdesk-server-deploy-$$"
cleanup() { rm -f "$TMP_BIN" "/tmp/fastdesk-server-toml-$$"; }
trap cleanup EXIT

if [[ -n "$LOCAL_BIN" && -f "$LOCAL_BIN" ]]; then
  cp "$LOCAL_BIN" "$TMP_BIN"
else
  REL_ASSET="fastdesk-server-linux-x64"
  if [[ "$REMOTE_ARCH" == "aarch64" || "$REMOTE_ARCH" == "arm64" ]]; then
    REL_ASSET="fastdesk-server-linux-arm64"
  fi
  DL_URL="https://github.com/${REPO_OWNER}/FastDesk/releases/latest/download/${REL_ASSET}"
  echo "Attempting prebuilt release download: $DL_URL"
  if curl -fsSL --max-time 25 "$DL_URL" -o "$TMP_BIN" 2>/dev/null; then
    echo "Downloaded release binary successfully."
  else
    echo "Prebuilt binary download from GitHub Releases failed ($DL_URL)."
    if [[ "${REMOTE_RAM:-0}" -lt 2000 ]]; then
      echo "ERROR: Could not download prebuilt binary, and target VPS has ${REMOTE_RAM:-unknown} MB RAM (< 2000 MB), so remote Rust compilation is disabled to avoid OOM."
      echo "Note: running fastdesk-server itself only requires ~15-30 MB RAM (MemoryMax=128M). Download fastdesk-server-linux-x64 / arm64 locally and pass --bin /path/to/fastdesk-server-linux-x64."
      exit 1
    fi
    echo "Download the prebuilt release binary and pass --bin /path/to/fastdesk-server for ${REMOTE_ARCH:-x86_64}."
    exit 1
  fi
fi

chmod +x "$TMP_BIN"
scp "${SCP_ARGS[@]}" "$TMP_BIN" "$HOST:/tmp/fastdesk-server.new"
ssh "${SSH_ARGS[@]}" "$HOST" "sudo mkdir -p /etc/fastdesk /usr/local/bin && sudo mv /tmp/fastdesk-server.new /usr/local/bin/fastdesk-server && sudo chmod +x /usr/local/bin/fastdesk-server"

echo "[3/5] Generating /etc/fastdesk/server.toml..."
SERVER_IP="${HOST#*@}"
if [[ -n "$DOMAIN" ]]; then
  PUBLIC_RELAY_URL="https://${DOMAIN}"
  PUBLIC_RV_URL="https://${DOMAIN}"
else
  PUBLIC_RELAY_URL="http://${SERVER_IP}:${PORT_RELAY}"
  PUBLIC_RV_URL="http://${SERVER_IP}:${PORT_RV}"
fi

if [[ "$REQUIRE_TOKEN" == "true" ]]; then
  if [[ -z "$ACCESS_TOKEN" ]]; then
    ACCESS_TOKEN="FD-$(openssl rand -hex 6 | tr '[:lower:]' '[:upper:]')"
  fi
  INVITE_CODES_TOML="\"${ACCESS_TOKEN}\""
else
  INVITE_CODES_TOML=""
fi

TMP_TOML="/tmp/fastdesk-server-toml-$$"
python3 - << PY
raw = open("$TMPL_FILE", "r", encoding="utf-8").read()
rep = {
    "__PORT_RELAY__": "$PORT_RELAY",
    "__PORT_RV__": "$PORT_RV",
    "__PUBLIC_RELAY_URL__": "$PUBLIC_RELAY_URL",
    "__REGION_LABEL__": "$REGION",
    "__REQUIRE_INVITE__": "$REQUIRE_TOKEN".lower(),
    "__INVITE_CODES_TOML__": '''$INVITE_CODES_TOML''',
    "__MAX_MBPS__": "$MAX_MBPS",
    "__QUOTA_GB__": "$QUOTA_GB",
}
for k, v in rep.items():
    raw = raw.replace(k, v)
open("$TMP_TOML", "w", encoding="utf-8").write(raw)
PY

scp "${SCP_ARGS[@]}" "$TMP_TOML" "$HOST:/tmp/fastdesk-server.toml"

echo "[4/5] Installing systemd unit (MemoryMax=128M, TasksMax=64)..."
ssh "${SSH_ARGS[@]}" "$HOST" "
sudo mv /tmp/fastdesk-server.toml /etc/fastdesk/server.toml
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
sudo systemctl restart fastdesk-server
curl -fsS --max-time 4 http://127.0.0.1:${PORT_RV}/health
"

echo ""
echo "[5/5] Verifying external /health and generating FastDesk import URI..."
if curl -fsS --max-time 5 "http://${SERVER_IP}:${PORT_RV}/health" 2>/dev/null; then
  echo ""
else
  echo "WARNING: External probe http://${SERVER_IP}:${PORT_RV}/health timed out. Open TCP ports ${PORT_RELAY} and ${PORT_RV} in your cloud firewall / UFW."
fi
echo "Also open UDP port ${PORT_RELAY}. Devices then keep a smooth picture when the line loses packets."

RELAY_URI="$(python3 - << PY
import base64, json
payload = {
    "v": 1,
    "relay_url": "$PUBLIC_RELAY_URL",
    "rendezvous_url": "$PUBLIC_RV_URL",
    "access_token": "$ACCESS_TOKEN",
    "region_label": "$REGION",
}
raw = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()
print("fastdesk://relay?data=" + base64.urlsafe_b64encode(raw).decode().rstrip("="))
PY
)"

echo "=================================================================="
echo "FastDesk Private Relay Ready!"
echo "Paste this link into FastDesk -> Workspace -> Self-Hosted Relay:"
echo "$RELAY_URI"
echo "=================================================================="

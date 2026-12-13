#!/usr/bin/env bash
set -euo pipefail

REPO="${KOMARI_STEAL_REPO:-Rem-nm/komari-steal-agent}"
VERSION="${KOMARI_STEAL_VERSION:-latest}"
BIN_PATH="/usr/local/bin/komari-steal-agent"
CFG_DIR="/etc/komari-steal-agent"
CFG_FILE="${CFG_DIR}/config.env"
SERVICE_FILE="/etc/systemd/system/komari-steal-agent.service"

ENDPOINT=""
TOKEN=""
UUID=""
NAME=""
INTERVAL="15"
UNINSTALL=0

usage() {
  cat <<EOF
komari-steal-agent installer

Usage:
  curl -fsSL https://raw.githubusercontent.com/${REPO}/main/install.sh | sudo bash -s -- \\
    --endpoint https://komari.example.com \\
    --token <INGEST_TOKEN> \\
    [--uuid <KOMARI_NODE_UUID>] \\
    [--name <ALIAS>] \\
    [--interval 15]

  Uninstall:
    sudo bash install.sh --uninstall
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    -e|--endpoint) ENDPOINT="$2"; shift 2 ;;
    -t|--token) TOKEN="$2"; shift 2 ;;
    -u|--uuid) UUID="$2"; shift 2 ;;
    -n|--name) NAME="$2"; shift 2 ;;
    -i|--interval) INTERVAL="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --uninstall) UNINSTALL=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

if [ "$(id -u)" -ne 0 ]; then
  echo "Please run as root (sudo)." >&2
  exit 1
fi

if [ "$UNINSTALL" -eq 1 ]; then
  systemctl disable --now komari-steal-agent.service 2>/dev/null || true
  rm -f "$SERVICE_FILE" "$BIN_PATH"
  rm -rf "$CFG_DIR"
  systemctl daemon-reload 2>/dev/null || true
  echo "[OK] komari-steal-agent uninstalled."
  exit 0
fi

if [ -z "$ENDPOINT" ] || [ -z "$TOKEN" ]; then
  echo "Error: --endpoint and --token are required." >&2
  usage
  exit 1
fi

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64) ASSET="komari-steal-agent-linux-x86_64.tar.gz" ;;
  aarch64|arm64) ASSET="komari-steal-agent-linux-aarch64.tar.gz" ;;
  *) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

if [ "$VERSION" = "latest" ]; then
  URL="https://github.com/${REPO}/releases/latest/download/${ASSET}"
else
  URL="https://github.com/${REPO}/releases/download/${VERSION}/${ASSET}"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "[1/3] Downloading ${ASSET} from ${URL}..."
curl -fsSL "$URL" -o "${TMP_DIR}/${ASSET}"
tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"
install -m 0755 "${TMP_DIR}/komari-steal-agent" "$BIN_PATH"

echo "[2/3] Writing ${CFG_FILE} (chmod 600)..."
mkdir -p "$CFG_DIR"
chmod 700 "$CFG_DIR"
umask 077
{
  printf 'KOMARI_STEAL_ENDPOINT=%s\n' "$ENDPOINT"
  printf 'KOMARI_STEAL_TOKEN=%s\n' "$TOKEN"
  [ -n "$UUID" ] && printf 'KOMARI_STEAL_UUID=%s\n' "$UUID"
  [ -n "$NAME" ] && printf 'KOMARI_STEAL_NAME=%s\n' "$NAME"
  printf 'KOMARI_STEAL_INTERVAL=%s\n' "$INTERVAL"
} > "$CFG_FILE"
chmod 600 "$CFG_FILE"

echo "[3/3] Installing systemd service..."
cat > "$SERVICE_FILE" <<EOF
[Unit]
Description=Komari CPU Steal Collector Agent
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
EnvironmentFile=${CFG_FILE}
ExecStart=${BIN_PATH} run
Restart=always
RestartSec=5
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now komari-steal-agent.service
systemctl --no-pager --lines=5 status komari-steal-agent.service || true
echo "[OK] komari-steal-agent installed and running."

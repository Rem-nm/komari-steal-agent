#!/usr/bin/env bash
set -euo pipefail

REPO="${KOMARI_STEAL_REPO:-Rem-nm/komari-steal-agent}"
VERSION="${KOMARI_STEAL_VERSION:-latest}"
BIN_PATH="/usr/local/bin/komari-steal-agent"
CFG_DIR="/etc/komari-steal-agent"
CFG_FILE="${CFG_DIR}/config.env"
SERVICE_FILE="/etc/systemd/system/komari-steal-agent.service"

ENDPOINT=""
TOKEN="${KOMARI_STEAL_TOKEN:-}"
export -n TOKEN
unset KOMARI_STEAL_TOKEN
ALLOW_INSECURE_HTTP="${KOMARI_STEAL_ALLOW_INSECURE_HTTP:-false}"
UUID=""
NAME=""
INTERVAL="15"
UNINSTALL=0

usage() {
  cat <<EOF
komari-steal-agent installer

Usage:
  sudo bash install.sh \\
    --endpoint https://komari.example.com \\
    [--uuid <KOMARI_NODE_UUID>] \\
    [--name <ALIAS>] \\
    [--interval 15] [--allow-insecure-http]

  Enter the token at the hidden prompt or supply KOMARI_STEAL_TOKEN.
  Non-loopback HTTP exposes the token and requires --allow-insecure-http
  or KOMARI_STEAL_ALLOW_INSECURE_HTTP=true.

  Uninstall:
    sudo bash install.sh --uninstall
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    -e|--endpoint) ENDPOINT="$2"; shift 2 ;;
    -t|--token)
      echo "Warning: --token exposes the token in process arguments. Prefer the prompt or KOMARI_STEAL_TOKEN." >&2
      TOKEN="$2"; shift 2 ;;
    --allow-insecure-http) ALLOW_INSECURE_HTTP=true; shift ;;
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

if [ -z "$ENDPOINT" ]; then
  echo "Error: --endpoint is required." >&2
  usage
  exit 1
fi

if [[ -z "$TOKEN" ]]; then
  if ! IFS= read -r -s -p "Ingest token: " TOKEN </dev/tty || [[ -z "$TOKEN" ]]; then
    echo "Error: enter a token at the prompt or set KOMARI_STEAL_TOKEN." >&2
    exit 1
  fi
  echo >&2
fi

for key in ENDPOINT TOKEN UUID NAME INTERVAL ALLOW_INSECURE_HTTP; do
  if [[ ${!key} =~ [[:cntrl:]] ]]; then
    echo "Error: $key contains control characters." >&2
    exit 1
  fi
done
if [[ "$ALLOW_INSECURE_HTTP" != true && "$ALLOW_INSECURE_HTTP" != false ]]; then
  echo "Error: KOMARI_STEAL_ALLOW_INSECURE_HTTP must be true or false." >&2
  exit 1
fi
if [[ $ENDPOINT == http://* && $ALLOW_INSECURE_HTTP == false ]]; then
  # Fail before installing a service that would refuse to start.
  authority=${ENDPOINT#http://}
  authority=${authority%%/*}
  if [[ ! ${authority,,} =~ ^(localhost|127(\.[0-9]{1,3}){3}|\[::1\])(:[0-9]+)?$ ]]; then
    echo "Error: use HTTPS for non-loopback hosts or explicitly pass --allow-insecure-http." >&2
    exit 1
  fi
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

echo "[1/3] Downloading and verifying ${ASSET} from ${URL}..."
curl --proto '=https' -fsSL "$URL" -o "${TMP_DIR}/${ASSET}"
curl --proto '=https' -fsSL "$URL.sha256" -o "${TMP_DIR}/${ASSET}.sha256"
(
  cd "$TMP_DIR"
  # Accept a bare digest or the release workflow's sha256sum line for this asset.
  checksum=$(<"$ASSET.sha256")
  checksum=${checksum%$'\r'}
  if [[ ! $checksum =~ ^([[:xdigit:]]{64})([[:blank:]]+\*?([^[:space:]]+))?$ ]] ||
     [[ -n ${BASH_REMATCH[3]:-} && ${BASH_REMATCH[3]} != "$ASSET" ]]; then
    echo "Error: invalid SHA-256 file for $ASSET." >&2
    exit 1
  fi
  printf '%s  %s\n' "${BASH_REMATCH[1]}" "$ASSET" | sha256sum --check -
)
tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR" komari-steal-agent
install -m 0755 "${TMP_DIR}/komari-steal-agent" "$BIN_PATH"

echo "[2/3] Writing ${CFG_FILE} (chmod 600)..."
mkdir -p "$CFG_DIR"
chmod 700 "$CFG_DIR"
umask 077
write_setting() {
  local value=${2//\\/\\\\}
  value=${value//\"/\\\"}
  printf 'KOMARI_STEAL_%s="%s"\n' "$1" "$value"
}
{
  write_setting ENDPOINT "$ENDPOINT"
  write_setting TOKEN "$TOKEN"
  [ -n "$UUID" ] && write_setting UUID "$UUID"
  [ -n "$NAME" ] && write_setting NAME "$NAME"
  write_setting INTERVAL "$INTERVAL"
  write_setting ALLOW_INSECURE_HTTP "$ALLOW_INSECURE_HTTP"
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
if ! systemctl enable komari-steal-agent.service; then
  echo "Error: failed to enable komari-steal-agent.service." >&2
  exit 1
fi
if ! systemctl restart komari-steal-agent.service; then
  echo "Error: failed to restart komari-steal-agent.service." >&2
  exit 1
fi
if ! systemctl is-active --quiet komari-steal-agent.service; then
  echo "Error: komari-steal-agent.service is not active after restart." >&2
  exit 1
fi
echo "[OK] komari-steal-agent installed and running."

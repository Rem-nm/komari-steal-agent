#!/usr/bin/env bash
# Exercise the installer offline in a private directory, without root or systemd.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p target
sandbox=$(mktemp -d "$PWD/target/install-test.XXXXXXXX")
trap 'rm -rf "$sandbox"' EXIT
export TMPDIR="$sandbox"

# Redirect all installation paths in the test copy.
sed -e 's|^BIN_PATH=.*|BIN_PATH="$TMPDIR/installed"|' \
    -e 's|^CFG_DIR=.*|CFG_DIR="$TMPDIR/config"|' \
    -e 's|^SERVICE_FILE=.*|SERVICE_FILE="$TMPDIR/agent.service"|' \
    install.sh > "$sandbox/install.sh"
cd "$sandbox"
if grep -Eq '/usr/local/|/etc/' install.sh; then
  echo 'Unexpected system path in test installer' >&2
  exit 1
fi

asset=komari-steal-agent-linux-x86_64.tar.gz
echo 'test binary' > komari-steal-agent
tar -czf "$asset" komari-steal-agent
sha256sum "$asset" > release.sha256

id() { echo 0; }
uname() { echo x86_64; }
systemctl() {
  echo "$*" >> "$TMPDIR/systemctl.log"
  [[ $1 != "${FAIL_SYSTEMCTL:-}" ]]
}
curl() {
  local url=${@: -3:1} output=${@: -1}
  # Check the environment inherited by an external download process.
  bash -c '[[ -z ${KOMARI_STEAL_TOKEN+x} && -z ${TOKEN+x} ]]' || return 1
  [[ $url == https://github.com/* && ${url##*/} == "${output##*/}" ]] || return 1
  cp "${url##*/}" "$output"
}
tar() {
  touch "$TMPDIR/extracted"
  command tar "$@"
}
export -f id uname systemctl curl tar
export TOKEN=unrelated KOMARI_STEAL_TOKEN=dummy
unset KOMARI_STEAL_ALLOW_INSECURE_HTTP
expect_rejection() {
  if bash install.sh --endpoint http://127.0.0.1:25774 "$@" >log 2>&1; then
    echo 'Expected installer to reject input' >&2
    exit 1
  fi
  [[ ! -e extracted && ! -e installed && ! -e config ]]
}

# Missing, malformed, mismatched and unrelated checksums must all fail before tar.
expect_rejection
echo 'invalid' > "$asset.sha256"
expect_rejection
printf '%064d  %s\n' 0 "$asset" > "$asset.sha256"
expect_rejection
sed "s/$asset/other.tar.gz/" release.sha256 > "$asset.sha256"
expect_rejection

cp release.sha256 "$asset.sha256"
expect_rejection --endpoint http://example.com
expect_rejection --endpoint $'https://example.com\ninvalid'
expect_rejection --name $'node\rtest'
expect_rejection --uuid $'uuid\t'
expect_rejection --interval $'15\x7f'
KOMARI_STEAL_TOKEN=$'dummy\nextra' expect_rejection
if grep -q dummy log; then
  echo 'Token appeared in error output' >&2
  exit 1
fi
KOMARI_STEAL_ALLOW_INSECURE_HTTP=$'true\nextra' expect_rejection

bash install.sh --endpoint http://127.0.0.1:25774 --name 'a "quoted" alias\'
cmp komari-steal-agent installed
[[ $(stat -c %a config/config.env) == 600 ]]
grep -Fxq 'KOMARI_STEAL_NAME="a \"quoted\" alias\\"' config/config.env
grep -Fxq 'KOMARI_STEAL_TOKEN="dummy"' config/config.env
grep -Fxq 'KOMARI_STEAL_ALLOW_INSECURE_HTTP="false"' config/config.env

cut -d' ' -f1 release.sha256 > "$asset.sha256"
bash install.sh --endpoint 'http://[::1]:25774' >/dev/null
bash install.sh --endpoint http://localhost >/dev/null
KOMARI_STEAL_ALLOW_INSECURE_HTTP=true bash install.sh --endpoint http://example.com >/dev/null
grep -Fxq 'KOMARI_STEAL_ALLOW_INSECURE_HTTP="true"' config/config.env
bash install.sh --endpoint http://example.com --allow-insecure-http >/dev/null
grep -Fxq 'KOMARI_STEAL_ALLOW_INSECURE_HTTP="true"' config/config.env

# Upgrade an existing installation with a new binary and configuration.
echo 'updated binary' > komari-steal-agent
command tar -czf "$asset" komari-steal-agent
sha256sum "$asset" > "$asset.sha256"
: > systemctl.log
bash install.sh --endpoint https://example.com --interval 30 >log
cmp komari-steal-agent installed
grep -Fxq 'KOMARI_STEAL_INTERVAL="30"' config/config.env
diff -u - systemctl.log <<'EOF'
daemon-reload
enable komari-steal-agent.service
restart komari-steal-agent.service
is-active --quiet komari-steal-agent.service
EOF
grep -Fq '[OK]' log

for step in enable restart is-active; do
  if FAIL_SYSTEMCTL="$step" bash install.sh --endpoint https://example.com >log 2>&1; then
    echo "Expected installation to fail when systemctl $step fails" >&2
    exit 1
  fi
  grep -q '^Error: .*komari-steal-agent\.service' log
  if grep -Fq '[OK]' log; then
    echo "Installer reported success after systemctl $step failed" >&2
    exit 1
  fi
done
echo 'Installer tests passed'

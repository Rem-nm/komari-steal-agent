# komari-steal-agent

Ultra-lightweight Rust **CPU Steal (`st`)** collector agent for [Komari Monitor](https://github.com/komari-monitor/komari) paired with [`komari-plugin-cpu-steal`](https://github.com/Rem-nm/komari-plugin-cpu-steal).

- **Tiny footprint**: ~1.6 MB stripped single binary, **< 1 MB RAM**, 0.0% CPU, zero OpenSSL / runtime dependencies (`rustls`).
- **Cross-architecture**: Linux `x86_64` and `aarch64` (ARM64).
- **Rich metrics from `/proc/stat`**: real-time `steal_pct`, active CPU steal share (`steal_of_active_pct` — catches host overcommitment even on low-load VPSes), and boot-cumulative averages.

## Install

Download and review the installer, then enter the ingest token at the hidden terminal prompt.

```bash
curl -fsSL https://raw.githubusercontent.com/Rem-nm/komari-steal-agent/main/install.sh -o install.sh
sudo bash install.sh --endpoint https://komari.example.com --uuid YOUR_NODE_UUID
```

For unattended installs, supply `KOMARI_STEAL_TOKEN` through your secret manager. If it is already exported, use the following command where sudo permits preserving that variable.

```bash
sudo --preserve-env=KOMARI_STEAL_TOKEN bash install.sh --endpoint https://komari.example.com
```

The installer verifies the archive against the matching GitHub Release `.sha256` file before extraction. Both files come from the same release, so you still need to trust the publisher. The service reads the token from `/etc/komari-steal-agent/config.env` (mode `0600`). The legacy `--token` option remains available, but its value can appear in process listings and shell history.

To uninstall, run `sudo bash install.sh --uninstall`.

## Endpoint policy

Use the final HTTPS URL. The agent does not follow redirects. Loopback HTTP works by default, including `http://127.0.0.1:25774`, `http://localhost` and `http://[::1]`.

For other HTTP hosts, the installer and agent require an explicit `--allow-insecure-http` or `KOMARI_STEAL_ALLOW_INSECURE_HTTP=true`. The installer saves this choice in the service configuration. **This sends the Bearer token in cleartext.** Existing remote HTTP deployments should switch to HTTPS or explicitly opt in before upgrading.

## CLI Usage

```bash
# Take a 1-second local sample and print JSON
komari-steal-agent once

# Enter a token without echoing it or putting it in the command line
(
  IFS= read -rs -p 'Ingest token: ' KOMARI_STEAL_TOKEN || exit 1
  echo
  export KOMARI_STEAL_TOKEN
  komari-steal-agent once --push --endpoint https://komari.example.com --uuid YOUR_NODE_UUID
)

# Run the continuous collector with the installed configuration
sudo komari-steal-agent run --env-file /etc/komari-steal-agent/config.env
```

After a failed report, the collector doubles the wait up to 16 times the normal interval (240 seconds at the 15-second default). A successful report restores the normal interval. If any CPU counter decreases, the collector discards that window and starts a new one. In `once` mode it exits with an error without printing or pushing the invalid sample.

## Build & Test

```bash
cargo test
cargo clippy --all-targets -- -D warnings
bash -n install.sh
bash tests/install.sh
cargo build --release
```

## License

MIT

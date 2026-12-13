# komari-steal-agent

Ultra-lightweight Rust **CPU Steal (`st`)** collector agent for [Komari Monitor](https://github.com/komari-monitor/komari) paired with [`komari-plugin-cpu-steal`](https://github.com/Rem-nm/komari-plugin-cpu-steal).

- **Tiny footprint**: ~1.6 MB stripped single binary, **< 1 MB RAM**, 0.0% CPU, zero OpenSSL / runtime dependencies (`rustls`).
- **Cross-architecture**: Linux `x86_64` and `aarch64` (ARM64).
- **Rich metrics from `/proc/stat`**: real-time `steal_pct`, active CPU steal share (`steal_of_active_pct` — catches host overcommitment even on low-load VPSes), and boot-cumulative averages.

## One-Line Install

```bash
curl -fsSL https://raw.githubusercontent.com/Rem-nm/komari-steal-agent/main/install.sh | sudo bash -s -- \
  --endpoint https://komari.example.com \
  --token <INGEST_TOKEN> \
  --uuid <KOMARI_NODE_UUID>
```

Uninstall:

```bash
curl -fsSL https://raw.githubusercontent.com/Rem-nm/komari-steal-agent/main/install.sh | sudo bash -s -- --uninstall
```

## CLI Usage

```bash
# Take a 1-second local sample and print JSON
komari-steal-agent once

# Sample and push once to verify connectivity
komari-steal-agent once --push --endpoint https://komari.example.com --token <TOKEN> --uuid <UUID>

# Run continuous collector (default interval: 15s)
komari-steal-agent run --env-file /etc/komari-steal-agent/config.env
```

## Build & Test

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## License

MIT

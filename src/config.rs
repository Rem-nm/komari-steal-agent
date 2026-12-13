use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Run,
    Once { sample_sec: u64, push: bool },
}

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub mode: Mode,
    pub endpoint: String,
    pub token: String,
    pub uuid: Option<String>,
    pub name: String,
    pub interval_sec: u64,
    pub timeout_sec: u64,
}

pub fn parse_env_file_content(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let mut val = v.trim();
            if ((val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\'')))
                && val.len() >= 2
            {
                val = &val[1..val.len() - 1];
            }
            if !key.is_empty() {
                map.insert(key.to_string(), val.to_string());
            }
        }
    }
    map
}

fn default_hostname() -> String {
    if let Ok(h) = fs::read_to_string("/etc/hostname") {
        let t = h.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    env::var("HOSTNAME").unwrap_or_else(|_| "unknown-host".to_string())
}

pub fn normalize_endpoint(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Some(base) = trimmed.strip_suffix("/api/plugin/cpu-steal/v1/report") {
        base.trim_end_matches('/').to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn print_help() {
    println!(
        "\
komari-steal-agent {ver}
Ultra-lightweight Rust CPU Steal (st) collector for Komari Monitor

USAGE:
  komari-steal-agent [run] [OPTIONS]
  komari-steal-agent once [--sample-sec N] [--push] [OPTIONS]

OPTIONS:
  -e, --endpoint <URL>     Komari base URL (env: KOMARI_STEAL_ENDPOINT)
  -t, --token <TOKEN>      Plugin ingest token (env: KOMARI_STEAL_TOKEN)
  -u, --uuid <UUID>        Komari node UUID (env: KOMARI_STEAL_UUID)
  -n, --name <NAME>        Node hostname/alias (env: KOMARI_STEAL_NAME)
  -i, --interval <SEC>     Report interval in seconds, 5..3600 (default: 15)
      --timeout <SEC>      HTTP timeout in seconds, 2..60 (default: 10)
      --env-file <PATH>    Load KEY=VALUE config file
      --sample-sec <SEC>   Sampling window for 'once' mode (default: 1)
      --push               Push the sampled point in 'once' mode
  -V, --version            Print version
  -h, --help               Print help",
        ver = env!("CARGO_PKG_VERSION")
    );
}

fn non_empty(opt: Option<String>) -> Option<String> {
    opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn resolve_layered(
    cli: Option<String>,
    file_val: Option<String>,
    env_val: Option<String>,
    prefer_file: bool,
) -> Option<String> {
    if prefer_file {
        non_empty(cli)
            .or_else(|| non_empty(file_val))
            .or_else(|| non_empty(env_val))
    } else {
        non_empty(cli)
            .or_else(|| non_empty(env_val))
            .or_else(|| non_empty(file_val))
    }
}

pub fn parse_args(args: &[String]) -> Result<Option<AgentConfig>, String> {
    let mut mode_str = "run".to_string();
    let mut env_file: Option<String> = None;
    let mut endpoint: Option<String> = None;
    let mut token: Option<String> = None;
    let mut uuid: Option<String> = None;
    let mut name: Option<String> = None;
    let mut interval_sec: Option<u64> = None;
    let mut timeout_sec: Option<u64> = None;
    let mut sample_sec: u64 = 1;
    let mut push = false;

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => {
                print_help();
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("komari-steal-agent {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "run" | "once" if i == 1 => {
                mode_str = arg.to_string();
            }
            "-e" | "--endpoint" => {
                i += 1;
                endpoint = Some(args.get(i).ok_or("--endpoint requires a value")?.clone());
            }
            "-t" | "--token" => {
                i += 1;
                token = Some(args.get(i).ok_or("--token requires a value")?.clone());
            }
            "-u" | "--uuid" => {
                i += 1;
                uuid = Some(args.get(i).ok_or("--uuid requires a value")?.clone());
            }
            "-n" | "--name" => {
                i += 1;
                name = Some(args.get(i).ok_or("--name requires a value")?.clone());
            }
            "-i" | "--interval" => {
                i += 1;
                let v = args.get(i).ok_or("--interval requires a value")?;
                interval_sec = Some(
                    v.parse::<u64>()
                        .map_err(|_| format!("invalid --interval: {v}"))?,
                );
            }
            "--timeout" => {
                i += 1;
                let v = args.get(i).ok_or("--timeout requires a value")?;
                timeout_sec = Some(
                    v.parse::<u64>()
                        .map_err(|_| format!("invalid --timeout: {v}"))?,
                );
            }
            "--env-file" => {
                i += 1;
                env_file = Some(args.get(i).ok_or("--env-file requires a value")?.clone());
            }
            "--sample-sec" => {
                i += 1;
                let v = args.get(i).ok_or("--sample-sec requires a value")?;
                sample_sec = v
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --sample-sec: {v}"))?
                    .clamp(1, 60);
            }
            "--push" => {
                push = true;
            }
            other => {
                return Err(format!("unknown argument: {other} (try --help)"));
            }
        }
        i += 1;
    }

    let has_env_file = env_file.is_some();
    let file_vars = if let Some(path) = env_file {
        let content = fs::read_to_string(Path::new(&path))
            .map_err(|e| format!("failed to read --env-file '{path}': {e}"))?;
        parse_env_file_content(&content)
    } else {
        HashMap::new()
    };

    let get_val = |cli: Option<String>, key: &str| -> Option<String> {
        resolve_layered(
            cli,
            file_vars.get(key).cloned(),
            env::var(key).ok(),
            has_env_file,
        )
    };

    let endpoint_val = get_val(endpoint, "KOMARI_STEAL_ENDPOINT")
        .map(|s| normalize_endpoint(&s))
        .unwrap_or_default();
    let token_val = get_val(token, "KOMARI_STEAL_TOKEN").unwrap_or_default();
    let uuid_val = get_val(uuid, "KOMARI_STEAL_UUID");
    let name_val = get_val(name, "KOMARI_STEAL_NAME").unwrap_or_else(default_hostname);

    let interval = interval_sec
        .or_else(|| {
            get_val(None, "KOMARI_STEAL_INTERVAL").and_then(|s| s.parse::<u64>().ok())
        })
        .unwrap_or(15)
        .clamp(5, 3600);

    let timeout = timeout_sec
        .or_else(|| {
            get_val(None, "KOMARI_STEAL_TIMEOUT").and_then(|s| s.parse::<u64>().ok())
        })
        .unwrap_or(10)
        .clamp(2, 60);

    let mode = if mode_str == "once" {
        Mode::Once { sample_sec, push }
    } else {
        Mode::Run
    };

    let needs_remote = matches!(mode, Mode::Run | Mode::Once { push: true, .. });
    if needs_remote {
        if endpoint_val.is_empty() {
            return Err("missing --endpoint / KOMARI_STEAL_ENDPOINT".to_string());
        }
        if !endpoint_val.starts_with("http://") && !endpoint_val.starts_with("https://") {
            return Err("endpoint must start with http:// or https://".to_string());
        }
        if token_val.is_empty() {
            return Err("missing --token / KOMARI_STEAL_TOKEN".to_string());
        }
    }

    Ok(Some(AgentConfig {
        mode,
        endpoint: endpoint_val,
        token: token_val,
        uuid: uuid_val,
        name: name_val,
        interval_sec: interval,
        timeout_sec: timeout,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_file_lines() {
        let raw = r#"
# comment
KOMARI_STEAL_ENDPOINT="https://komari.example.com/"
export KOMARI_STEAL_TOKEN='abc123'
KOMARI_STEAL_INTERVAL=20
"#;
        let map = parse_env_file_content(raw);
        assert_eq!(
            map.get("KOMARI_STEAL_ENDPOINT").map(String::as_str),
            Some("https://komari.example.com/")
        );
        assert_eq!(map.get("KOMARI_STEAL_TOKEN").map(String::as_str), Some("abc123"));
        assert_eq!(map.get("KOMARI_STEAL_INTERVAL").map(String::as_str), Some("20"));
    }

    #[test]
    fn normalizes_endpoint_url() {
        assert_eq!(
            normalize_endpoint("https://komari.example.com/"),
            "https://komari.example.com"
        );
        assert_eq!(
            normalize_endpoint("https://komari.example.com/api/plugin/cpu-steal/v1/report"),
            "https://komari.example.com"
        );
    }

    #[test]
    fn env_file_precedence_and_empty_env_fallback() {
        // Explicit --env-file overrides process env, while CLI still wins
        assert_eq!(
            resolve_layered(None, Some("from-file".into()), Some("from-env".into()), true),
            Some("from-file".into())
        );
        assert_eq!(
            resolve_layered(Some("from-cli".into()), Some("from-file".into()), Some("from-env".into()), true),
            Some("from-cli".into())
        );
        // Empty process env var must not mask file value even when prefer_file=false
        assert_eq!(
            resolve_layered(None, Some("from-file".into()), Some("   ".into()), false),
            Some("from-file".into())
        );
    }
}

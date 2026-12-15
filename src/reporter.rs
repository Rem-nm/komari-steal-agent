use crate::config::AgentConfig;
use crate::proc_stat::StealMetrics;
use serde::Serialize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Serialize)]
pub struct ReportPayload<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<&'a str>,
    pub name: &'a str,
    pub ts: u64,
    pub steal_pct: f64,
    pub total_used_pct: f64,
    pub steal_of_active_pct: f64,
    pub boot_steal_pct: f64,
    pub boot_steal_of_active_pct: f64,
    pub cores: u32,
    pub interval_sec: u64,
    pub agent_version: &'static str,
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn build_payload<'a>(
    cfg: &'a AgentConfig,
    m: StealMetrics,
    interval_sec: u64,
) -> ReportPayload<'a> {
    ReportPayload {
        uuid: cfg.uuid.as_deref(),
        name: &cfg.name,
        ts: now_epoch_ms(),
        steal_pct: m.steal_pct,
        total_used_pct: m.total_used_pct,
        steal_of_active_pct: m.steal_of_active_pct,
        boot_steal_pct: m.boot_steal_pct,
        boot_steal_of_active_pct: m.boot_steal_of_active_pct,
        cores: m.cores,
        interval_sec,
        agent_version: env!("CARGO_PKG_VERSION"),
    }
}

pub struct Reporter {
    agent: ureq::Agent,
    report_url: String,
    auth_header: String,
    user_agent: String,
}

impl Reporter {
    pub fn new(cfg: &AgentConfig) -> Self {
        let agent = ureq::AgentBuilder::new()
            // Only send credentials to the configured endpoint.
            .redirects(0)
            .timeout_connect(Duration::from_secs(cfg.timeout_sec.min(10)))
            .timeout(Duration::from_secs(cfg.timeout_sec))
            .build();
        Self {
            agent,
            report_url: format!("{}/api/plugin/cpu-steal/v1/report", cfg.endpoint),
            auth_header: format!("Bearer {}", cfg.token),
            user_agent: format!("komari-steal-agent/{}", env!("CARGO_PKG_VERSION")),
        }
    }

    pub fn send(&self, payload: &ReportPayload<'_>) -> Result<String, String> {
        let resp = self
            .agent
            .post(&self.report_url)
            .set("Authorization", &self.auth_header)
            .set("User-Agent", &self.user_agent)
            .set("Content-Type", "application/json")
            .send_json(payload);

        match resp {
            Ok(r) => {
                let status = r.status();
                if !(200..300).contains(&status) {
                    return Err(format!("unexpected HTTP {status} (redirects disabled)"));
                }
                let body = r.into_string().unwrap_or_default();
                let snippet: String = body.chars().take(160).collect();
                Ok(format!("HTTP {status}: {snippet}"))
            }
            Err(ureq::Error::Status(code, r)) => {
                let body = r.into_string().unwrap_or_default();
                let snippet: String = body.chars().take(160).collect();
                Err(format!("HTTP {code}: {snippet}"))
            }
            Err(ureq::Error::Transport(t)) => Err(format!(
                "transport error ({:?}): {}",
                t.kind(),
                t.message().unwrap_or("request failed")
            )),
        }
    }
}

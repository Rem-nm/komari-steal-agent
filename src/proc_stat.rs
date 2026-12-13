use std::fs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CpuTimes {
    pub user: u64,
    pub nice: u64,
    pub system: u64,
    pub idle: u64,
    pub iowait: u64,
    pub irq: u64,
    pub softirq: u64,
    pub steal: u64,
    pub cores: u32,
}

impl CpuTimes {
    pub fn active(&self) -> u64 {
        self.user
            .saturating_add(self.nice)
            .saturating_add(self.system)
            .saturating_add(self.irq)
            .saturating_add(self.softirq)
            .saturating_add(self.steal)
    }

    pub fn total(&self) -> u64 {
        self.active()
            .saturating_add(self.idle)
            .saturating_add(self.iowait)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StealMetrics {
    pub steal_pct: f64,
    pub total_used_pct: f64,
    pub steal_of_active_pct: f64,
    pub boot_steal_pct: f64,
    pub boot_steal_of_active_pct: f64,
    pub cores: u32,
}

fn round2(val: f64) -> f64 {
    if !val.is_finite() || val <= 0.0 {
        return 0.0;
    }
    let clamped = val.min(100.0);
    (clamped * 100.0).round() / 100.0
}

pub fn parse_proc_stat(content: &str) -> Result<CpuTimes, String> {
    let mut agg: Option<[u64; 8]> = None;
    let mut cores: u32 = 0;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("cpu ") || trimmed.starts_with("cpu\t") {
            let mut nums = trimmed
                .split_whitespace()
                .skip(1)
                .map(|tok| tok.parse::<u64>());
            let mut vals = [0u64; 8];
            for slot in &mut vals {
                match nums.next() {
                    Some(Ok(v)) => *slot = v,
                    Some(Err(e)) => return Err(format!("invalid /proc/stat integer: {e}")),
                    None => break,
                }
            }
            agg = Some(vals);
        } else if let Some(rest) = trimmed.strip_prefix("cpu") {
            if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                cores = cores.saturating_add(1);
            }
        }
    }

    let vals = agg.ok_or_else(|| "missing aggregate 'cpu' line in /proc/stat".to_string())?;
    Ok(CpuTimes {
        user: vals[0],
        nice: vals[1],
        system: vals[2],
        idle: vals[3],
        iowait: vals[4],
        irq: vals[5],
        softirq: vals[6],
        steal: vals[7],
        cores: cores.max(1),
    })
}

pub fn read_proc_stat() -> Result<CpuTimes, String> {
    let content =
        fs::read_to_string("/proc/stat").map_err(|e| format!("failed to read /proc/stat: {e}"))?;
    parse_proc_stat(&content)
}

pub fn compute_metrics(prev: CpuTimes, curr: CpuTimes) -> StealMetrics {
    let d_user = curr.user.saturating_sub(prev.user);
    let d_nice = curr.nice.saturating_sub(prev.nice);
    let d_sys = curr.system.saturating_sub(prev.system);
    let d_idle = curr.idle.saturating_sub(prev.idle);
    let d_iowait = curr.iowait.saturating_sub(prev.iowait);
    let d_irq = curr.irq.saturating_sub(prev.irq);
    let d_softirq = curr.softirq.saturating_sub(prev.softirq);
    let d_steal = curr.steal.saturating_sub(prev.steal);

    let d_active = d_user
        .saturating_add(d_nice)
        .saturating_add(d_sys)
        .saturating_add(d_irq)
        .saturating_add(d_softirq)
        .saturating_add(d_steal);
    let d_total = d_active.saturating_add(d_idle).saturating_add(d_iowait);

    let steal_pct = if d_total > 0 {
        round2((d_steal as f64) * 100.0 / (d_total as f64))
    } else {
        0.0
    };
    let total_used_pct = if d_total > 0 {
        round2((d_active as f64) * 100.0 / (d_total as f64))
    } else {
        0.0
    };
    let steal_of_active_pct = if d_active > 0 {
        round2((d_steal as f64) * 100.0 / (d_active as f64))
    } else {
        0.0
    };

    let boot_total = curr.total();
    let boot_active = curr.active();
    let boot_steal_pct = if boot_total > 0 {
        round2((curr.steal as f64) * 100.0 / (boot_total as f64))
    } else {
        0.0
    };
    let boot_steal_of_active_pct = if boot_active > 0 {
        round2((curr.steal as f64) * 100.0 / (boot_active as f64))
    } else {
        0.0
    };

    StealMetrics {
        steal_pct,
        total_used_pct,
        steal_of_active_pct,
        boot_steal_pct,
        boot_steal_of_active_pct,
        cores: curr.cores,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_1: &str = "\
cpu  1000 100 500 8000 200 10 20 170 0 0
cpu0 500 50 250 4000 100 5 10 85 0 0
cpu1 500 50 250 4000 100 5 10 85 0 0
intr 12345
";

    const SAMPLE_2: &str = "\
cpu  1200 100 600 8500 200 10 20 370 0 0
cpu0 600 50 300 4250 100 5 10 185 0 0
cpu1 600 50 300 4250 100 5 10 185 0 0
";

    #[test]
    fn parses_standard_proc_stat() {
        let t = parse_proc_stat(SAMPLE_1).unwrap();
        assert_eq!(t.user, 1000);
        assert_eq!(t.steal, 170);
        assert_eq!(t.cores, 2);
        assert_eq!(t.total(), 10000);
    }

    #[test]
    fn computes_steal_and_active_share() {
        let t1 = parse_proc_stat(SAMPLE_1).unwrap();
        let t2 = parse_proc_stat(SAMPLE_2).unwrap();
        let m = compute_metrics(t1, t2);
        // Deltas: user=200, sys=100, steal=200 -> active=500; idle=500 -> total=1000
        assert_eq!(m.steal_pct, 20.0);
        assert_eq!(m.total_used_pct, 50.0);
        assert_eq!(m.steal_of_active_pct, 40.0);
        assert_eq!(m.cores, 2);
        assert!(m.steal_pct <= m.total_used_pct);
        assert!(m.steal_of_active_pct <= 100.0);
    }

    #[test]
    fn handles_zero_delta_safely() {
        let t1 = parse_proc_stat(SAMPLE_1).unwrap();
        let m = compute_metrics(t1, t1);
        assert_eq!(m.steal_pct, 0.0);
        assert_eq!(m.total_used_pct, 0.0);
        assert_eq!(m.steal_of_active_pct, 0.0);
        assert_eq!(m.boot_steal_pct, 1.7);
    }

    #[test]
    fn rejects_missing_cpu_line() {
        assert!(parse_proc_stat("intr 123\nctxt 456\n").is_err());
    }
}

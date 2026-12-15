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

pub fn compute_metrics(baseline: &mut CpuTimes, curr: CpuTimes) -> Option<StealMetrics> {
    // Advance even when a counter reset invalidates this window.
    let prev = std::mem::replace(baseline, curr);
    let delta = CpuTimes {
        user: curr.user.checked_sub(prev.user)?,
        nice: curr.nice.checked_sub(prev.nice)?,
        system: curr.system.checked_sub(prev.system)?,
        idle: curr.idle.checked_sub(prev.idle)?,
        iowait: curr.iowait.checked_sub(prev.iowait)?,
        irq: curr.irq.checked_sub(prev.irq)?,
        softirq: curr.softirq.checked_sub(prev.softirq)?,
        steal: curr.steal.checked_sub(prev.steal)?,
        cores: curr.cores,
    };
    let d_steal = delta.steal;
    let d_active = delta.active();
    let d_total = delta.total();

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

    Some(StealMetrics {
        steal_pct,
        total_used_pct,
        steal_of_active_pct,
        boot_steal_pct,
        boot_steal_of_active_pct,
        cores: curr.cores,
    })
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
        let mut t1 = parse_proc_stat(SAMPLE_1).unwrap();
        let t2 = parse_proc_stat(SAMPLE_2).unwrap();
        let m = compute_metrics(&mut t1, t2).unwrap();
        // Deltas: user=200, sys=100, steal=200 -> active=500; idle=500 -> total=1000
        assert_eq!(m.steal_pct, 20.0);
        assert_eq!(m.total_used_pct, 50.0);
        assert_eq!(m.steal_of_active_pct, 40.0);
        assert_eq!(m.cores, 2);
        assert!(m.steal_pct <= m.total_used_pct);
        assert!(m.steal_of_active_pct <= 100.0);
    }

    #[test]
    fn any_counter_rollback_discards_window_and_rebuilds_baseline() {
        let first = parse_proc_stat(SAMPLE_1).unwrap();
        let second = parse_proc_stat(SAMPLE_2).unwrap();
        for i in 0..8 {
            let mut baseline = first;
            let counters = [
                &mut baseline.user,
                &mut baseline.nice,
                &mut baseline.system,
                &mut baseline.idle,
                &mut baseline.iowait,
                &mut baseline.irq,
                &mut baseline.softirq,
                &mut baseline.steal,
            ];
            *counters[i] += 1;
            assert_eq!(compute_metrics(&mut baseline, first), None);
            assert_eq!(baseline, first);
            let metrics = compute_metrics(&mut baseline, second).unwrap();
            assert_eq!(metrics.steal_pct, 20.0);
            assert_eq!(baseline, second);
        }
    }

    #[test]
    fn handles_zero_delta_safely() {
        let mut t1 = parse_proc_stat(SAMPLE_1).unwrap();
        let t2 = t1;
        let m = compute_metrics(&mut t1, t2).unwrap();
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

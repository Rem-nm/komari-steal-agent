mod config;
mod proc_stat;
mod reporter;

use config::{parse_args, Mode};
use proc_stat::{compute_metrics, read_proc_stat};
use reporter::{build_payload, Reporter};
use std::env;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

fn report_delay_secs(interval: u64, consecutive_failures: u32) -> u64 {
    // Double after each failure, up to 16 times the normal interval.
    interval.saturating_mul(1 << consecutive_failures.min(4))
}

fn sleep_interruptible(total: Duration, running: &AtomicBool) {
    let deadline = Instant::now() + total;
    while running.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let step = (deadline - now).min(Duration::from_millis(250));
        thread::sleep(step);
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let cfg = match parse_args(&args) {
        Ok(Some(c)) => c,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("[komari-steal-agent] config error: {e}");
            return ExitCode::from(2);
        }
    };

    let running = Arc::new(AtomicBool::new(true));
    {
        let r = Arc::clone(&running);
        let _ = ctrlc::set_handler(move || {
            r.store(false, Ordering::SeqCst);
        });
    }

    match cfg.mode {
        Mode::Once { sample_sec, push } => {
            let mut t1 = match read_proc_stat() {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("[komari-steal-agent] {e}");
                    return ExitCode::FAILURE;
                }
            };
            sleep_interruptible(Duration::from_secs(sample_sec), &running);
            if !running.load(Ordering::Relaxed) {
                return ExitCode::SUCCESS;
            }
            let t2 = match read_proc_stat() {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("[komari-steal-agent] {e}");
                    return ExitCode::FAILURE;
                }
            };
            let Some(metrics) = compute_metrics(&mut t1, t2) else {
                eprintln!("[komari-steal-agent] CPU counter decreased, discarding sample");
                return ExitCode::FAILURE;
            };
            let payload = build_payload(&cfg, metrics, sample_sec);
            match serde_json::to_string_pretty(&payload) {
                Ok(s) => println!("{s}"),
                Err(e) => {
                    eprintln!("[komari-steal-agent] serialize error: {e}");
                    return ExitCode::FAILURE;
                }
            }
            if push {
                let rep = Reporter::new(&cfg);
                match rep.send(&payload) {
                    Ok(msg) => eprintln!("[komari-steal-agent] pushed ok: {msg}"),
                    Err(e) => {
                        eprintln!("[komari-steal-agent] push failed: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Mode::Run => {
            let rep = Reporter::new(&cfg);
            let mut prev = match read_proc_stat() {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("[komari-steal-agent] {e}");
                    return ExitCode::FAILURE;
                }
            };
            eprintln!(
                "[komari-steal-agent] started v{} (node={}, interval={}s, endpoint={})",
                env!("CARGO_PKG_VERSION"),
                cfg.uuid.as_deref().unwrap_or(&cfg.name),
                cfg.interval_sec,
                cfg.endpoint
            );

            // Short 2s warmup sample so dashboard gets first real reading immediately after startup
            let mut first = true;
            let mut consecutive_failures: u32 = 0;
            let mut last_sample_at = Instant::now();

            while running.load(Ordering::Relaxed) {
                let wait_secs = if first {
                    first = false;
                    2
                } else {
                    report_delay_secs(cfg.interval_sec, consecutive_failures)
                };
                sleep_interruptible(Duration::from_secs(wait_secs), &running);
                if !running.load(Ordering::Relaxed) {
                    break;
                }

                let curr = match read_proc_stat() {
                    Ok(t) => t,
                    Err(e) => {
                        eprintln!("[komari-steal-agent] read error: {e}");
                        continue;
                    }
                };
                let actual_interval = last_sample_at.elapsed().as_secs().max(1);
                last_sample_at = Instant::now();
                let Some(metrics) = compute_metrics(&mut prev, curr) else {
                    eprintln!("[komari-steal-agent] CPU counter decreased, baseline reset");
                    continue;
                };

                let payload = build_payload(&cfg, metrics, actual_interval);
                match rep.send(&payload) {
                    Ok(_) => {
                        if consecutive_failures > 0 {
                            eprintln!(
                                "[komari-steal-agent] connection recovered after {consecutive_failures} failure(s)"
                            );
                            consecutive_failures = 0;
                        }
                    }
                    Err(e) => {
                        consecutive_failures = consecutive_failures.saturating_add(1);
                        if consecutive_failures <= 3 || consecutive_failures % 10 == 0 {
                            eprintln!(
                                "[komari-steal-agent] report failed (#{consecutive_failures}): {e}, retry in {}s",
                                report_delay_secs(cfg.interval_sec, consecutive_failures)
                            );
                        }
                    }
                }
            }

            eprintln!("[komari-steal-agent] stopped gracefully");
            ExitCode::SUCCESS
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_delay_doubles_and_stays_capped() {
        assert_eq!(
            [0, 1, 2, 3, 4, 5, u32::MAX].map(|n| report_delay_secs(15, n)),
            [15, 30, 60, 120, 240, 240, 240]
        );
        assert_eq!(report_delay_secs(3600, u32::MAX), 16 * 3600);
        assert_eq!(report_delay_secs(3600, 0), 3600);
    }
}

use serde::Serialize;
use std::fs;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
pub struct BoxVitals {
    pub cpu_pct: f64,
    pub load_1m: f64,
    pub mem_used_gb: f64,
    pub mem_total_gb: f64,
    pub uptime_secs: u64,
    pub temp_c: Option<f64>,
}

struct CpuSample {
    idle: u64,
    total: u64,
}

struct CachedVitals {
    at: Instant,
    vitals: BoxVitals,
}

pub struct VitalsReader {
    last_cpu: Mutex<Option<CpuSample>>,
    cache: Mutex<Option<CachedVitals>>,
}

impl VitalsReader {
    pub fn new() -> Self {
        let initial = read_cpu_sample();
        Self {
            last_cpu: Mutex::new(initial),
            cache: Mutex::new(None),
        }
    }

    pub fn read(&self) -> BoxVitals {
        if let Ok(guard) = self.cache.lock() {
            if let Some(cached) = guard.as_ref() {
                if cached.at.elapsed() < Duration::from_secs(2) {
                    return cached.vitals.clone();
                }
            }
        }

        let cpu_pct = self.sample_cpu_pct();
        let load_1m = read_load_1m().unwrap_or(0.0);
        let (mem_used_gb, mem_total_gb) = read_memory_gb().unwrap_or((0.0, 0.0));
        let uptime_secs = read_uptime_secs();
        let temp_c = read_temp_c();

        let vitals = BoxVitals {
            cpu_pct,
            load_1m,
            mem_used_gb,
            mem_total_gb,
            uptime_secs,
            temp_c,
        };

        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some(CachedVitals {
                at: Instant::now(),
                vitals: vitals.clone(),
            });
        }

        vitals
    }

    fn sample_cpu_pct(&self) -> f64 {
        let Some(curr) = read_cpu_sample() else {
            return 0.0;
        };
        let Ok(mut prev_guard) = self.last_cpu.lock() else {
            return 0.0;
        };
        let pct = match prev_guard.as_ref() {
            Some(prev) => {
                let d_total = curr.total.saturating_sub(prev.total);
                let d_idle = curr.idle.saturating_sub(prev.idle);
                if d_total == 0 {
                    0.0
                } else {
                    ((d_total - d_idle) as f64 / d_total as f64 * 100.0).clamp(0.0, 100.0)
                }
            }
            None => 0.0,
        };
        *prev_guard = Some(curr);
        pct
    }
}

pub fn read_uptime_secs() -> u64 {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .map(|v| v.max(0.0) as u64)
        .unwrap_or(0)
}

fn read_cpu_sample() -> Option<CpuSample> {
    let raw = fs::read_to_string("/proc/stat").ok()?;
    let line = raw.lines().next()?;
    let nums: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|t| t.parse::<u64>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
    let total: u64 = nums.iter().sum();
    Some(CpuSample { idle, total })
}

fn read_load_1m() -> Option<f64> {
    let raw = fs::read_to_string("/proc/loadavg").ok()?;
    raw.split_whitespace().next()?.parse::<f64>().ok()
}

fn read_memory_gb() -> Option<(f64, f64)> {
    let raw = fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = None;
    let mut avail_kb = None;
    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next()?.parse::<u64>().ok();
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    let total = total_kb? as f64;
    let avail = avail_kb.unwrap_or(0) as f64;
    let used = (total - avail).max(0.0);
    let div = 1024.0 * 1024.0;
    Some((used / div, total / div))
}

fn read_temp_c() -> Option<f64> {
    let entries = fs::read_dir("/sys/class/thermal").ok()?;
    let mut best: Option<f64> = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("thermal_zone") {
            continue;
        }
        let temp_path = entry.path().join("temp");
        if let Ok(raw) = fs::read_to_string(temp_path) {
            if let Ok(milli) = raw.trim().parse::<f64>() {
                let c = milli / 1000.0;
                if (5.0..120.0).contains(&c) {
                    best = Some(best.map_or(c, |b| b.max(c)));
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_linux_vitals() {
        let reader = VitalsReader::new();
        let v = reader.read();
        assert!(v.mem_total_gb > 0.0);
        assert!(v.uptime_secs > 0);
    }
}

use crate::CpuTicks;
use std::fs;

pub struct Os;

impl Os {
    pub fn new() -> Self {
        Self
    }

    pub fn cpu_ticks(&self) -> Option<CpuTicks> {
        parse_stat(&fs::read_to_string("/proc/stat").ok()?)
    }

    pub fn memory_mb(&self) -> Option<(u64, u64)> {
        parse_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)
    }
}

fn parse_stat(raw: &str) -> Option<CpuTicks> {
    // user nice system idle iowait irq softirq steal
    let t: Vec<u64> = raw.lines().next()?.split_whitespace().skip(1).take(8).filter_map(|v| v.parse().ok()).collect();
    let total = t.iter().sum::<u64>();
    Some(CpuTicks { busy: total - t.get(3)? - t.get(4)?, total })
}

fn parse_meminfo(raw: &str) -> Option<(u64, u64)> {
    let kb = |key: &str| raw.lines().find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse::<u64>().ok());
    let total = kb("MemTotal:")?;
    Some(((total - kb("MemAvailable:")?) / 1024, total / 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_files() {
        let t = parse_stat("cpu  10 0 10 70 10 0 0 0 0 0\ncpu0 1 1 1 1\n").unwrap();
        assert_eq!((t.busy, t.total), (20, 100));
        assert_eq!(parse_meminfo("MemTotal: 4096 kB\nMemFree: 1 kB\nMemAvailable: 1024 kB\n"), Some((3, 4)));
    }
}

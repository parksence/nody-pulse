//! CPU·메모리·GPU 사용량을 외부 프로세스 없이 읽는다. 위젯과 에이전트가 함께 쓴다.

#[cfg(windows)]
mod gpu_windows;
#[cfg(not(target_os = "macos"))]
mod nvml;
#[cfg_attr(target_os = "macos", path = "os_macos.rs")]
#[cfg_attr(windows, path = "os_windows.rs")]
#[cfg_attr(not(any(target_os = "macos", windows)), path = "os_linux.rs")]
mod os;

use nody_pulse_core::model::{GpuInfo, HwSnapshot};

#[cfg(windows)]
pub use os::self_ram_kb;

/// 부팅 이후 누적 CPU 시간. 단위는 OS마다 다르고 비율만 쓴다.
#[derive(Clone, Copy, Default)]
struct CpuTicks {
    busy: u64,
    total: u64,
}

impl CpuTicks {
    fn pct_since(self, prev: Self) -> Option<u8> {
        let total = self.total.checked_sub(prev.total).filter(|t| *t > 0)?;
        Some((self.busy.saturating_sub(prev.busy) * 100 / total).min(100) as u8)
    }
}

pub struct Sampler {
    os: os::Os,
    prev: CpuTicks,
    cpu_pct: u8,
    cpu_sub: String,
    gpu: GpuSampler,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Self {
        let os = os::Os::new();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        Self {
            prev: os.cpu_ticks().unwrap_or_default(),
            os,
            cpu_pct: 0,
            cpu_sub: format!("{cores} cores"),
            gpu: GpuSampler::new(),
        }
    }

    /// CPU 사용률은 직전 호출 이후의 평균이다.
    pub fn sample(&mut self) -> HwSnapshot {
        if let Some(now) = self.os.cpu_ticks() {
            if let Some(pct) = now.pct_since(self.prev) {
                self.cpu_pct = pct;
                self.prev = now;
            }
        }
        let (ram_used_mb, ram_total_mb) = self.os.memory_mb().unwrap_or((0, 0));
        let mut hw = HwSnapshot {
            cpu_pct: self.cpu_pct,
            cpu_sub: self.cpu_sub.clone(),
            ram_pct: (ram_used_mb * 100).checked_div(ram_total_mb).unwrap_or(0).min(100) as u8,
            ram_used_mb,
            ram_total_mb,
            ..Default::default()
        };
        if cfg!(target_os = "macos") {
            // Apple Silicon은 GPU가 시스템 메모리를 함께 쓴다.
            hw.vram_used_mb = Some(ram_used_mb);
            hw.vram_total_mb = Some(ram_total_mb);
            hw.gpu_backend = "통합 메모리".to_string();
        } else {
            hw.set_gpus(self.gpu.sample());
            hw.gpu_backend = hw.gpus.first().map(|g| g.name.clone()).unwrap_or_else(|| "GPU 없음".to_string());
        }
        hw
    }
}

/// NVIDIA는 NVML로(온도 포함), Windows의 나머지 GPU는 성능 카운터로 읽는다.
struct GpuSampler {
    #[cfg(not(target_os = "macos"))]
    nvml: Option<nvml::Nvml>,
    #[cfg(windows)]
    counters: Option<gpu_windows::GpuCounters>,
}

impl GpuSampler {
    fn new() -> Self {
        #[cfg(not(target_os = "macos"))]
        let nvml = nvml::Nvml::open();
        Self {
            #[cfg(windows)]
            counters: gpu_windows::GpuCounters::open(nvml.is_some()),
            #[cfg(not(target_os = "macos"))]
            nvml,
        }
    }

    fn sample(&mut self) -> Vec<GpuInfo> {
        #[allow(unused_mut)]
        let mut out = Vec::new();
        #[cfg(not(target_os = "macos"))]
        if let Some(n) = &self.nvml {
            out.extend(n.sample());
        }
        #[cfg(windows)]
        if let Some(c) = &mut self.counters {
            out.extend(c.sample());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_pct_uses_only_the_delta() {
        let prev = CpuTicks { busy: 900, total: 1000 };
        assert_eq!(CpuTicks { busy: 925, total: 1100 }.pct_since(prev), Some(25));
        assert_eq!(prev.pct_since(prev), None);
    }

    /// 실행하는 컴퓨터에서 실제로 값을 읽는다.
    #[test]
    fn samples_this_machine() {
        let mut s = Sampler::new();
        // macOS의 HOST_CPU_LOAD_INFO 카운터는 커널 틱 주기에 따라 최대 ~1초 뒤에 갱신될 수 있다.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut hw = s.sample();
        while hw.cpu_pct == 0 && std::time::Instant::now() < deadline {
            let step = std::time::Instant::now() + std::time::Duration::from_millis(100);
            while std::time::Instant::now() < step {
                std::hint::spin_loop();
            }
            hw = s.sample();
        }
        println!("{hw:?}");
        assert!(hw.cpu_pct > 0);
        assert!(hw.ram_total_mb > 512 && hw.ram_used_mb > 0 && hw.ram_used_mb < hw.ram_total_mb);
    }
}

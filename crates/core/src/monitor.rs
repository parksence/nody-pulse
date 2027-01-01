//! 사용량 기록, 경고 판단, 모델 적재 전 메모리 예상.

use crate::model::HwSnapshot;
use std::collections::VecDeque;

pub const HISTORY_MS: u64 = 5 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub at_ms: u64,
    pub cpu: u8,
    pub ram: u8,
    /// 전용 메모리가 큰 순서로 최대 네 개
    pub gpus: [Option<u8>; 4],
}

/// 최근 5분 기록. 수집 간격이 달라져도 그래프가 맞도록 시각을 함께 둔다.
#[derive(Debug, Clone, Default)]
pub struct History {
    samples: VecDeque<Sample>,
}

impl History {
    pub fn push(&mut self, at_ms: u64, hw: &HwSnapshot) {
        let gpus = std::array::from_fn(|i| hw.gpus.get(i).and_then(|g| g.pct));
        self.samples.push_back(Sample { at_ms, cpu: hw.cpu_pct, ram: hw.ram_pct, gpus });
        while self.samples.front().is_some_and(|s| s.at_ms + HISTORY_MS < at_ms) {
            self.samples.pop_front();
        }
    }

    /// (x, y)를 0~1로 정규화해 돌려준다. x=1이 가장 최근이다.
    pub fn points(&self, value: impl Fn(&Sample) -> Option<u8>) -> Vec<(f32, f32)> {
        let Some(last) = self.samples.back() else { return Vec::new() };
        self.samples
            .iter()
            .filter_map(|s| {
                let x = 1.0 - (last.at_ms - s.at_ms) as f32 / HISTORY_MS as f32;
                Some((x, value(s)?.min(100) as f32 / 100.0))
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alert {
    GpuHot { temp_c: u32 },
    VramFull { pct: u32 },
}

impl Alert {
    pub fn message(self) -> String {
        match self {
            Self::GpuHot { temp_c } => format!("GPU 온도가 {temp_c}°C까지 올랐습니다."),
            Self::VramFull { pct } => format!("VRAM을 {pct}% 쓰고 있습니다. 모델을 내리면 회수할 수 있습니다."),
        }
    }
}

/// 기준을 넘는 순간 한 번만 알리고, 충분히 내려가야 다시 알린다.
#[derive(Debug, Default)]
pub struct AlertTracker {
    hot: bool,
    full: bool,
}

impl AlertTracker {
    pub fn check(&mut self, hw: &HwSnapshot, temp_limit_c: u32, vram_limit_pct: u32) -> Vec<Alert> {
        let mut out = Vec::new();
        if let Some(temp_c) = hw.gpus.iter().filter_map(|g| g.temp_c).max() {
            if temp_c >= temp_limit_c && !self.hot {
                self.hot = true;
                out.push(Alert::GpuHot { temp_c });
            } else if temp_c + 5 <= temp_limit_c {
                self.hot = false;
            }
        }
        let fullest = hw
            .gpus
            .iter()
            .filter_map(|g| Some((g.vram_used_mb? * 100 / g.vram_total_mb.filter(|t| *t > 0)?) as u32))
            .max();
        if let Some(pct) = fullest {
            if pct >= vram_limit_pct && !self.full {
                self.full = true;
                out.push(Alert::VramFull { pct });
            } else if pct + 5 <= vram_limit_pct {
                self.full = false;
            }
        }
        out
    }
}

/// 모델을 올리면 VRAM이 모자랄 것 같을 때 (필요량, 쓸 수 있는 양)을 MB로 돌려준다.
///
/// 필요량은 파일 크기에 KV 캐시 등의 여유(10% + 512MB)를 더한 어림값이다.
pub fn vram_shortage(
    model_bytes: u64,
    total_mb: Option<u64>,
    used_mb: Option<u64>,
    reclaim_mb: u64,
) -> Option<(u64, u64)> {
    if model_bytes == 0 {
        return None;
    }
    let total = total_mb.filter(|t| *t > 0)?;
    let need = model_bytes / 1_048_576 * 11 / 10 + 512;
    let free = total.saturating_sub(used_mb.unwrap_or(0).saturating_sub(reclaim_mb));
    (need > free).then_some((need, free))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GpuInfo;

    fn hw(temp: u32, used: u64) -> HwSnapshot {
        let mut h = HwSnapshot { cpu_pct: 50, ..Default::default() };
        h.set_gpus(vec![GpuInfo {
            temp_c: Some(temp),
            vram_used_mb: Some(used),
            vram_total_mb: Some(100),
            ..Default::default()
        }]);
        h
    }

    #[test]
    fn history_drops_old_samples_and_normalizes() {
        let mut h = History::default();
        h.push(0, &hw(40, 1));
        h.push(HISTORY_MS / 2, &hw(40, 1));
        assert_eq!(h.points(|s| Some(s.cpu)), [(0.5, 0.5), (1.0, 0.5)]);
        h.push(HISTORY_MS + 1, &hw(40, 1));
        assert_eq!(h.points(|s| Some(s.cpu)).len(), 2);
        assert!(h.points(|s| s.gpus[0]).is_empty());
    }

    #[test]
    fn alerts_fire_once_until_recovered() {
        let mut t = AlertTracker::default();
        assert_eq!(t.check(&hw(86, 10), 85, 95), [Alert::GpuHot { temp_c: 86 }]);
        assert!(t.check(&hw(88, 10), 85, 95).is_empty());
        assert!(t.check(&hw(83, 10), 85, 95).is_empty());
        assert!(t.check(&hw(85, 10), 85, 95).is_empty(), "기준 근처에서 반복해 알리지 않는다");
        t.check(&hw(70, 10), 85, 95);
        assert_eq!(t.check(&hw(85, 96), 85, 95), [Alert::GpuHot { temp_c: 85 }, Alert::VramFull { pct: 96 }]);
    }

    #[test]
    fn shortage_counts_memory_freed_by_swap() {
        let gb = 1024 * 1024 * 1024;
        assert_eq!(vram_shortage(8 * gb, Some(12288), Some(9000), 8500), None);
        assert!(vram_shortage(8 * gb, Some(12288), Some(9000), 0).is_some());
        assert_eq!(vram_shortage(8 * gb, None, None, 0), None, "VRAM을 모르면 막지 않는다");
    }
}

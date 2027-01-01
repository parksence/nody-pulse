//! 작업 관리자와 같은 성능 카운터로 AMD·Intel(과 NVML이 없는 NVIDIA) GPU를 읽는다.
//! 이 카운터에는 온도가 없다.

use nody_pulse_core::model::GpuInfo;
use std::collections::HashMap;
use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};

const VENDOR_NVIDIA: u32 = 0x10DE;
const VENDOR_MICROSOFT: u32 = 0x1414;

struct Adapter {
    luid: String,
    name: String,
    vram_total_mb: u64,
}

pub struct GpuCounters {
    query: isize,
    engine: isize,
    memory: isize,
    adapters: Vec<Adapter>,
    /// 성능 카운터 응답을 받는 자리. 잴 때마다 새로 만들지 않고 다시 쓴다.
    buf: Vec<u64>,
}

impl GpuCounters {
    /// NVIDIA를 NVML이 맡고 있으면 `skip_nvidia`로 중복을 피한다.
    pub fn open(skip_nvidia: bool) -> Option<Self> {
        let adapters = list_adapters(skip_nvidia);
        if adapters.is_empty() {
            return None;
        }
        Self::with_adapters(adapters)
    }

    fn with_adapters(adapters: Vec<Adapter>) -> Option<Self> {
        unsafe {
            let (mut query, mut engine, mut memory) = (0isize, 0isize, 0isize);
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let ok = PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut engine) == 0
                && PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut memory) == 0;
            let me = Self { query, engine, memory, adapters, buf: Vec::new() };
            if !ok {
                return None;
            }
            PdhCollectQueryData(query); // 사용률은 두 번째 수집부터 계산된다.
            Some(me)
        }
    }

    pub fn sample(&mut self) -> Vec<GpuInfo> {
        unsafe { PdhCollectQueryData(self.query) };
        let util = utilization_by_adapter(&read_array(self.engine, &mut self.buf));
        let mem = read_array(self.memory, &mut self.buf);
        self.adapters
            .iter()
            .map(|a| GpuInfo {
                name: a.name.clone(),
                pct: Some(util.get(&a.luid).copied().unwrap_or(0.0).clamp(0.0, 100.0).round() as u8),
                temp_c: None,
                vram_used_mb: mem
                    .iter()
                    .find(|(n, _)| luid_of(n) == Some(a.luid.as_str()))
                    .map(|(_, bytes)| (*bytes / 1_048_576.0) as u64),
                vram_total_mb: Some(a.vram_total_mb),
            })
            .collect()
    }
}

impl Drop for GpuCounters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

fn list_adapters(skip_nvidia: bool) -> Vec<Adapter> {
    let mut out = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break };
            let Ok(d) = adapter.GetDesc1() else { continue };
            let software = d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || d.VendorId == VENDOR_MICROSOFT;
            if software || (skip_nvidia && d.VendorId == VENDOR_NVIDIA) {
                continue;
            }
            let len = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
            out.push(Adapter {
                luid: format!("luid_0x{:08X}_0x{:08X}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart),
                name: short_name(&String::from_utf16_lossy(&d.Description[..len])),
                vram_total_mb: d.DedicatedVideoMemory as u64 / 1_048_576,
            });
        }
    }
    out
}

fn short_name(full: &str) -> String {
    ["NVIDIA ", "GeForce ", "AMD ", "Intel(R) ", "(TM)", "(R)"].iter().fold(full.to_string(), |s, cut| s.replace(cut, ""))
}

/// `pid_12_luid_0x00000000_0x0000D1F3_phys_0_eng_0_engtype_3D`에서 luid 부분만 꺼낸다.
fn luid_of(instance: &str) -> Option<&str> {
    let start = instance.find("luid_")?;
    instance.get(start..start + "luid_0x00000000_0x00000000".len())
}

/// 프로세스별 값을 엔진끼리 더한 뒤 가장 바쁜 엔진을 그 GPU의 사용률로 본다. 작업 관리자와 같은 방식이다.
fn utilization_by_adapter(rows: &[(String, f64)]) -> HashMap<String, f64> {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for (name, pct) in rows {
        if let Some(i) = name.find("luid_") {
            *engines.entry(&name[i..]).or_default() += pct;
        }
    }
    let mut out = HashMap::new();
    for (engine, pct) in engines {
        if let Some(luid) = luid_of(engine) {
            let best: &mut f64 = out.entry(luid.to_string()).or_default();
            *best = best.max(pct);
        }
    }
    out
}

fn read_array(counter: isize, buf: &mut Vec<u64>) -> Vec<(String, f64)> {
    unsafe {
        let (mut bytes, mut count) = (0u32, 0u32);
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None) != PDH_MORE_DATA {
            return Vec::new();
        }
        // 구조체 배열 뒤에 이름 문자열이 이어지므로 8바이트 정렬 버퍼로 받는다.
        buf.resize((bytes as usize).div_ceil(8), 0);
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(items)) != 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(items, count as usize)
            .iter()
            .filter(|it| it.FmtValue.CStatus <= 1) // 0: 유효, 1: 새 데이터
            .filter_map(|it| Some((it.szName.to_string().ok()?, it.FmtValue.Anonymous.doubleValue)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busiest_engine_wins() {
        let row = |s: &str, v| (s.to_string(), v);
        let u = utilization_by_adapter(&[
            row("pid_1_luid_0x00000000_0x0000D1F3_phys_0_eng_0_engtype_3D", 20.0),
            row("pid_2_luid_0x00000000_0x0000D1F3_phys_0_eng_0_engtype_3D", 15.0),
            row("pid_2_luid_0x00000000_0x0000D1F3_phys_0_eng_5_engtype_Copy", 30.0),
            row("pid_2_luid_0x00000000_0x00000ABC_phys_0_eng_0_engtype_3D", 5.0),
        ]);
        assert_eq!(u["luid_0x00000000_0x0000D1F3"], 35.0);
        assert_eq!(u["luid_0x00000000_0x00000ABC"], 5.0);
    }

    #[test]
    fn shortens_names() {
        assert_eq!(short_name("Intel(R) Arc(TM) A770 Graphics"), "Arc A770 Graphics");
        assert_eq!(short_name("AMD Radeon RX 7900 XTX"), "Radeon RX 7900 XTX");
    }

    /// GPU가 없는 CI에서도 카운터를 열고 수집하는 호출 자체는 확인한다.
    #[test]
    fn counters_can_be_collected() {
        let fake = Adapter { luid: "luid_0x00000000_0x00000000".into(), name: "x".into(), vram_total_mb: 1 };
        match GpuCounters::with_adapters(vec![fake]) {
            Some(mut c) => println!("{:?}", c.sample()),
            None => println!("이 Windows에는 GPU 카운터가 없음"),
        }
    }
}

//! NVIDIA 드라이버에 들어 있는 NVML을 실행 중에 불러온다. 드라이버가 없으면 조용히 건너뛴다.

use libloading::Library;
use nody_pulse_core::model::GpuInfo;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};

type Device = *mut c_void;

#[repr(C)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
struct Memory {
    total: u64,
    free: u64,
    used: u64,
}

type GetUtil = unsafe extern "C" fn(Device, *mut Utilization) -> c_int;
type GetMem = unsafe extern "C" fn(Device, *mut Memory) -> c_int;
type GetTemp = unsafe extern "C" fn(Device, c_int, *mut c_uint) -> c_int;

pub struct Nvml {
    lib: Library,
    devices: Vec<(Device, String)>,
    util: GetUtil,
    mem: GetMem,
    temp: GetTemp,
}

// NVML은 여러 스레드에서 호출해도 안전하다고 문서화되어 있다.
unsafe impl Send for Nvml {}

impl Nvml {
    pub fn open() -> Option<Self> {
        unsafe {
            let lib = load_library()?;
            let init = *lib.get::<unsafe extern "C" fn() -> c_int>(b"nvmlInit_v2\0").ok()?;
            let count = *lib.get::<unsafe extern "C" fn(*mut c_uint) -> c_int>(b"nvmlDeviceGetCount_v2\0").ok()?;
            let handle = *lib
                .get::<unsafe extern "C" fn(c_uint, *mut Device) -> c_int>(b"nvmlDeviceGetHandleByIndex_v2\0")
                .ok()?;
            let name =
                *lib.get::<unsafe extern "C" fn(Device, *mut c_char, c_uint) -> c_int>(b"nvmlDeviceGetName\0").ok()?;
            let util = *lib.get::<GetUtil>(b"nvmlDeviceGetUtilizationRates\0").ok()?;
            let mem = *lib.get::<GetMem>(b"nvmlDeviceGetMemoryInfo\0").ok()?;
            let temp = *lib.get::<GetTemp>(b"nvmlDeviceGetTemperature\0").ok()?;
            if init() != 0 {
                return None;
            }
            let mut me = Self { lib, devices: Vec::new(), util, mem, temp };
            let mut n = 0;
            if count(&mut n) != 0 {
                return None;
            }
            for i in 0..n {
                let mut dev: Device = std::ptr::null_mut();
                if handle(i, &mut dev) != 0 || dev.is_null() {
                    continue;
                }
                let mut buf = [0 as c_char; 96];
                let label = if name(dev, buf.as_mut_ptr(), buf.len() as c_uint) == 0 {
                    let full = CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
                    full.trim_start_matches("NVIDIA ").trim_start_matches("GeForce ").to_string()
                } else {
                    format!("NVIDIA #{i}")
                };
                me.devices.push((dev, label));
            }
            (!me.devices.is_empty()).then_some(me)
        }
    }

    pub fn sample(&self) -> Vec<GpuInfo> {
        self.devices
            .iter()
            .map(|(dev, name)| unsafe {
                let mut util = Utilization { gpu: 0, memory: 0 };
                let mut mem = Memory { total: 0, free: 0, used: 0 };
                let mut temp = 0;
                let mem_ok = (self.mem)(*dev, &mut mem) == 0;
                GpuInfo {
                    name: name.clone(),
                    pct: ((self.util)(*dev, &mut util) == 0).then(|| util.gpu.min(100) as u8),
                    temp_c: ((self.temp)(*dev, 0, &mut temp) == 0).then_some(temp),
                    vram_used_mb: mem_ok.then_some(mem.used / 1_048_576),
                    vram_total_mb: mem_ok.then_some(mem.total / 1_048_576),
                }
            })
            .collect()
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        unsafe {
            if let Ok(f) = self.lib.get::<unsafe extern "C" fn() -> c_int>(b"nvmlShutdown\0") {
                f();
            }
        }
    }
}

#[cfg(windows)]
unsafe fn load_library() -> Option<Library> {
    use libloading::os::windows::{Library as WinLibrary, LOAD_LIBRARY_SEARCH_SYSTEM32};
    // 실행 파일 옆에 놓인 가짜 nvml.dll을 읽지 않도록 System32에서만 찾는다.
    WinLibrary::load_with_flags("nvml.dll", LOAD_LIBRARY_SEARCH_SYSTEM32).ok().map(Into::into)
}

#[cfg(not(windows))]
unsafe fn load_library() -> Option<Library> {
    Library::new("libnvidia-ml.so.1").ok()
}

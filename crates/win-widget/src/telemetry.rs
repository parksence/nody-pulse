#![cfg(windows)]

use nody_pulse_core::model::HwSnapshot;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{FILETIME, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes};

// ---- Dynamic NVML C ABI (zero nvidia-smi.exe process spawning!) ----

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type FnNvmlInit = unsafe extern "C" fn() -> i32;
type FnNvmlShutdown = unsafe extern "C" fn() -> i32;
type FnNvmlDeviceGetHandleByIndex = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type FnNvmlDeviceGetUtil = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;
type FnNvmlDeviceGetMem = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32;
type FnNvmlDeviceGetTemp = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;

struct NvmlHandle {
    _lib: HMODULE,
    device: *mut c_void,
    shutdown: Option<FnNvmlShutdown>,
    get_util: FnNvmlDeviceGetUtil,
    get_mem: FnNvmlDeviceGetMem,
    get_temp: Option<FnNvmlDeviceGetTemp>,
}

unsafe impl Send for NvmlHandle {}

impl NvmlHandle {
    fn try_load() -> Option<Self> {
        unsafe {
            let wide: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
            let lib = LoadLibraryW(PCWSTR(wide.as_ptr())).ok()?;
            let init_ptr = GetProcAddress(lib, PCSTR(b"nvmlInit_v2\0".as_ptr()))
                .or_else(|| GetProcAddress(lib, PCSTR(b"nvmlInit\0".as_ptr())))?;
            let init: FnNvmlInit = std::mem::transmute(init_ptr);
            if init() != 0 {
                return None;
            }
            let get_handle_ptr =
                GetProcAddress(lib, PCSTR(b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr()))
                    .or_else(|| GetProcAddress(lib, PCSTR(b"nvmlDeviceGetHandleByIndex\0".as_ptr())))?;
            let get_handle: FnNvmlDeviceGetHandleByIndex = std::mem::transmute(get_handle_ptr);
            let mut device: *mut c_void = std::ptr::null_mut();
            if get_handle(0, &mut device) != 0 || device.is_null() {
                return None;
            }
            let get_util: FnNvmlDeviceGetUtil =
                std::mem::transmute(GetProcAddress(lib, PCSTR(b"nvmlDeviceGetUtilizationRates\0".as_ptr()))?);
            let get_mem: FnNvmlDeviceGetMem =
                std::mem::transmute(GetProcAddress(lib, PCSTR(b"nvmlDeviceGetMemoryInfo\0".as_ptr()))?);
            let get_temp: Option<FnNvmlDeviceGetTemp> =
                GetProcAddress(lib, PCSTR(b"nvmlDeviceGetTemperature\0".as_ptr())).map(|f| std::mem::transmute(f));
            let shutdown: Option<FnNvmlShutdown> =
                GetProcAddress(lib, PCSTR(b"nvmlShutdown\0".as_ptr())).map(|f| std::mem::transmute(f));

            Some(Self {
                _lib: lib,
                device,
                shutdown,
                get_util,
                get_mem,
                get_temp,
            })
        }
    }

    fn read(&self) -> (Option<u8>, Option<u32>, Option<u64>, Option<u64>) {
        unsafe {
            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            let gpu_pct = if (self.get_util)(self.device, &mut util) == 0 {
                Some(util.gpu.min(100) as u8)
            } else {
                None
            };

            let mut mem = NvmlMemory { total: 0, free: 0, used: 0 };
            let (vram_used, vram_total) = if (self.get_mem)(self.device, &mut mem) == 0 {
                (Some(mem.used / 1_048_576), Some(mem.total / 1_048_576))
            } else {
                (None, None)
            };

            let temp = self.get_temp.and_then(|f| {
                let mut t = 0u32;
                if f(self.device, 0, &mut t) == 0 {
                    Some(t)
                } else {
                    None
                }
            });

            (gpu_pct, temp, vram_used, vram_total)
        }
    }
}

impl Drop for NvmlHandle {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown {
            unsafe {
                let _ = shutdown();
            }
        }
    }
}

pub struct WinTelemetry {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    nvml: Option<NvmlHandle>,
}

impl WinTelemetry {
    pub fn new() -> Self {
        let (idle, kernel, user) = read_cpu_times();
        Self {
            prev_idle: idle,
            prev_kernel: kernel,
            prev_user: user,
            nvml: NvmlHandle::try_load(),
        }
    }

    pub fn sample(&mut self) -> (HwSnapshot, u64) {
        let (idle, kernel, user) = read_cpu_times();
        let d_idle = idle.saturating_sub(self.prev_idle);
        let d_kernel = kernel.saturating_sub(self.prev_kernel);
        let d_user = user.saturating_sub(self.prev_user);
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;

        let total = d_kernel.saturating_add(d_user);
        let cpu_pct = if total > 0 {
            let busy = total.saturating_sub(d_idle);
            ((busy * 100) / total).min(100) as u8
        } else {
            0
        };

        let (ram_pct, ram_used_mb, ram_total_mb) = read_ram();
        let (gpu_pct, gpu_temp_c, vram_used_mb, vram_total_mb) = self
            .nvml
            .as_ref()
            .map(|n| n.read())
            .unwrap_or((None, None, None, None));

        let gpu_backend = if self.nvml.is_some() {
            "NVML direct".to_string()
        } else {
            "PDH direct".to_string()
        };

        let hw = HwSnapshot {
            cpu_pct,
            cpu_sub: format!("{} cores", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)),
            ram_pct,
            ram_used_mb,
            ram_total_mb,
            gpu_pct,
            gpu_temp_c,
            vram_used_mb,
            vram_total_mb,
            gpu_backend,
        };

        let self_ram_kb = read_self_working_set_kb();
        (hw, self_ram_kb)
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> (u64, u64, u64) {
    unsafe {
        let mut idle = zeroed();
        let mut kernel = zeroed();
        let mut user = zeroed();
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            (filetime_to_u64(idle), filetime_to_u64(kernel), filetime_to_u64(user))
        } else {
            (0, 0, 0)
        }
    }
}

fn read_ram() -> (u8, u64, u64) {
    unsafe {
        let mut mem: MEMORYSTATUSEX = zeroed();
        mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut mem).is_ok() {
            let total_mb = mem.ullTotalPhys / 1_048_576;
            let avail_mb = mem.ullAvailPhys / 1_048_576;
            let used_mb = total_mb.saturating_sub(avail_mb);
            (mem.dwMemoryLoad.min(100) as u8, used_mb, total_mb)
        } else {
            (0, 0, 0)
        }
    }
}

pub fn read_self_working_set_kb() -> u64 {
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
            (pmc.WorkingSetSize / 1024) as u64
        } else {
            0
        }
    }
}

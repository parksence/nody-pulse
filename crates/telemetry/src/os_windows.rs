use crate::CpuTicks;
use std::mem::{size_of, zeroed};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes};

pub struct Os;

impl Os {
    pub fn new() -> Self {
        Self
    }

    pub fn cpu_ticks(&self) -> Option<CpuTicks> {
        let (mut idle, mut kernel, mut user) = Default::default();
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
        let n = |ft: FILETIME| (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64;
        // kernel에는 idle이 들어 있다.
        let total = n(kernel) + n(user);
        Some(CpuTicks { busy: total - n(idle), total })
    }

    pub fn memory_mb(&self) -> Option<(u64, u64)> {
        let mut mem = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe { GlobalMemoryStatusEx(&mut mem).ok()? };
        Some(((mem.ullTotalPhys - mem.ullAvailPhys) / 1_048_576, mem.ullTotalPhys / 1_048_576))
    }
}

pub fn self_ram_kb() -> u64 {
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = zeroed();
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        match GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, size) {
            Ok(()) => pmc.WorkingSetSize as u64 / 1024,
            Err(_) => 0,
        }
    }
}

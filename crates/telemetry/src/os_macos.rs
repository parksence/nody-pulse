use crate::CpuTicks;

pub struct Os {
    host: libc::mach_port_t,
}

impl Os {
    #[allow(deprecated)] // mach2 크레이트를 더하지 않으려고 libc의 선언을 쓴다.
    pub fn new() -> Self {
        Self { host: unsafe { libc::mach_host_self() } }
    }

    pub fn cpu_ticks(&self) -> Option<CpuTicks> {
        unsafe {
            let mut info: libc::host_cpu_load_info = std::mem::zeroed();
            let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
            let kr = libc::host_statistics64(
                self.host,
                libc::HOST_CPU_LOAD_INFO,
                &mut info as *mut _ as *mut _,
                &mut count,
            );
            if kr != libc::KERN_SUCCESS {
                return None;
            }
            let t = info.cpu_ticks.map(u64::from);
            let total = t.iter().sum::<u64>();
            Some(CpuTicks { busy: total - t[libc::CPU_STATE_IDLE as usize], total })
        }
    }

    /// (사용, 전체). 활성·고정·압축 페이지를 사용 중으로 본다.
    pub fn memory_mb(&self) -> Option<(u64, u64)> {
        unsafe {
            let mut total = 0u64;
            let mut len = std::mem::size_of::<u64>();
            let name = c"hw.memsize".as_ptr();
            if libc::sysctlbyname(name, &mut total as *mut _ as *mut _, &mut len, std::ptr::null_mut(), 0) != 0 {
                return None;
            }
            let mut vm: libc::vm_statistics64 = std::mem::zeroed();
            let mut count = libc::HOST_VM_INFO64_COUNT;
            let kr = libc::host_statistics64(self.host, libc::HOST_VM_INFO64, &mut vm as *mut _ as *mut _, &mut count);
            if kr != libc::KERN_SUCCESS {
                return None;
            }
            let pages = vm.active_count as u64 + vm.wire_count as u64 + vm.compressor_page_count as u64;
            let used = pages * libc::sysconf(libc::_SC_PAGESIZE) as u64;
            Some((used.min(total) / 1_048_576, total / 1_048_576))
        }
    }
}

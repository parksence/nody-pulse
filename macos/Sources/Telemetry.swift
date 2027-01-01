import Darwin
import Foundation

/// Mach 커널 API로 CPU와 메모리를 읽는다. 외부 프로세스를 띄우지 않는다.
final class Telemetry {
    private let host = mach_host_self()
    private let totalBytes = ProcessInfo.processInfo.physicalMemory
    private let cores = ProcessInfo.processInfo.activeProcessorCount
    private var prev: [UInt64] = []

    func sample() -> HwSnapshot {
        let usedMb = memoryUsedBytes() / 1_048_576
        let totalMb = totalBytes / 1_048_576
        return HwSnapshot(
            cpuPct: cpuPct(),
            cpuSub: "\(cores) cores",
            ramPct: Int(min(100, usedMb * 100 / max(totalMb, 1))),
            ramUsedMb: usedMb,
            ramTotalMb: totalMb
        )
    }

    private func read<T>(_ value: inout T, _ call: (host_info64_t, inout mach_msg_type_number_t) -> kern_return_t) -> Bool {
        var count = mach_msg_type_number_t(MemoryLayout<T>.stride / MemoryLayout<integer_t>.stride)
        let capacity = Int(count)
        return withUnsafeMutablePointer(to: &value) {
            $0.withMemoryRebound(to: integer_t.self, capacity: capacity) { call($0, &count) }
        } == KERN_SUCCESS
    }

    private func cpuPct() -> Int {
        var info = host_cpu_load_info()
        guard read(&info, { host_statistics(host, HOST_CPU_LOAD_INFO, $0, &$1) }) else { return 0 }
        let t = info.cpu_ticks
        let now = [t.0, t.1, t.2, t.3].map(UInt64.init) // user, system, idle, nice
        defer { prev = now }
        guard prev.count == 4 else { return 0 }
        // 커널의 32비트 누적값이 한 바퀴 돌면 이번 측정은 건너뛴다.
        guard zip(now, prev).allSatisfy({ $0 >= $1 }) else { return 0 }
        let delta = zip(now, prev).map { $0 - $1 }
        let total = delta.reduce(0, +)
        return total > 0 ? Int((total - delta[2]) * 100 / total) : 0
    }

    private func memoryUsedBytes() -> UInt64 {
        var vm = vm_statistics64()
        guard read(&vm, { host_statistics64(host, HOST_VM_INFO64, $0, &$1) }) else { return 0 }
        let pages = UInt64(vm.active_count) + UInt64(vm.wire_count) + UInt64(vm.compressor_page_count)
        return min(pages * UInt64(vm_kernel_page_size), totalBytes)
    }

    func selfMemoryMb() -> Double {
        var info = task_vm_info_data_t()
        guard read(&info, { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &$1) }) else { return 0 }
        return Double(info.phys_footprint) / 1_048_576
    }
}

import Foundation

enum Provider: String, Codable, CaseIterable {
    case ollama = "Ollama"
    case lmStudio = "LM Studio"
    case llamaCpp = "llama.cpp"
    case vllm = "vLLM"

    var label: String { rawValue }
}

enum LlmState: String, Codable {
    case loaded = "Loaded"
    case loading = "Loading"
    case idle = "Idle"
    case offline = "Offline"

    var label: String {
        switch self {
        case .loaded: return "사용 중"
        case .loading: return "불러오는 중"
        case .idle: return "대기 중"
        case .offline: return "꺼짐"
        }
    }
}

// 필드 이름은 원격 에이전트가 보내는 JSON과 같다(snake_case는 디코더가 바꿔 준다).

struct InstalledModel: Codable, Equatable, Identifiable {
    var name: String
    var sizeBytes: UInt64
    var provider: Provider
    var id: String { "\(provider.rawValue)/\(name)" }
    var sizeText: String { sizeBytes > 0 ? String(format: "%.1f GB", Double(sizeBytes) / 1_073_741_824) : "-" }
}

struct LoadedModel: Codable, Equatable {
    var name: String
    var instanceId: String
    var provider: Provider
    var vramMb: UInt64
    var ttlLabel: String
}

struct LlmSnapshot: Codable, Equatable {
    var endpointLabel = ""
    var state = LlmState.offline
    var activeModel: String?
    var installed: [InstalledModel] = []
    var loaded: [LoadedModel] = []

    var vramUsedMb: UInt64 { loaded.reduce(0) { $0 + $1.vramMb } }
    var ollamaOnline: Bool { endpointLabel.contains(Provider.ollama.label) }
    /// 응답한 서버 이름들. v0.2 에이전트가 붙이던 앞머리는 뺀다.
    var servers: String { endpointLabel.replacingOccurrences(of: "LOCAL LLM · ", with: "") }
    var title: String? {
        guard let activeModel else { return nil }
        return loaded.count > 1 ? "\(activeModel) +\(loaded.count - 1)" : activeModel
    }

    /// llama.cpp와 vLLM은 서버를 끄기 전에는 모델을 내릴 수 없다.
    var canUnload: Bool { loaded.contains { $0.provider == .ollama || $0.provider == .lmStudio } }

    func isLoaded(_ m: InstalledModel) -> Bool {
        loaded.contains { $0.provider == m.provider && $0.name == m.name }
    }
}

struct GpuInfo: Codable, Equatable {
    var name: String
    var pct: Int?
    var tempC: Int?
    var vramUsedMb: UInt64?
    var vramTotalMb: UInt64?
}

struct HwSnapshot: Codable, Equatable {
    var cpuPct = 0
    var cpuSub = ""
    var ramPct = 0
    var ramUsedMb: UInt64 = 0
    var ramTotalMb: UInt64 = 0
    var vramUsedMb: UInt64?
    var vramTotalMb: UInt64?
    var gpus: [GpuInfo] = []
}

struct RemoteSnapshot: Codable {
    var hw: HwSnapshot
    var llm: LlmSnapshot
}

struct Sample {
    let at: Date
    let cpu: Int
    let ram: Int
    let gpus: [Int?]
}

struct NodeState {
    var name: String
    var online = true
    var hw = HwSnapshot()
    var llm = LlmSnapshot()
    var history: [Sample] = []
    /// 지금 올리거나 내리는 모델. 끝날 때까지 조회 결과보다 우선해 보여 준다.
    var busy: String?
    /// 연결하지 못한 이유
    var error: String?
    var notice: String?
    var noticeUntil = Date.distantPast

    static let historySeconds: TimeInterval = 300

    mutating func record(_ hw: HwSnapshot, at now: Date = Date()) {
        self.hw = hw
        history.append(Sample(at: now, cpu: hw.cpuPct, ram: hw.ramPct, gpus: hw.gpus.map(\.pct)))
        history.removeAll { now.timeIntervalSince($0.at) > Self.historySeconds }
    }

    mutating func setLlm(_ next: LlmSnapshot) {
        llm = next
        if let busy {
            llm.state = .loading
            llm.activeModel = busy
        }
    }

    var visibleNotice: String? { Date() < noticeUntil ? notice : nil }
}

enum Version {
    static let releases = URL(string: "https://github.com/parksence/nody-pulse/releases/latest")!

    static func parse(_ s: String) -> [Int]? {
        let parts = s.drop { $0 == "v" }.split(separator: ".", omittingEmptySubsequences: false).map { Int($0) }
        return parts.count == 3 && !parts.contains(nil) ? parts.compactMap { $0 } : nil
    }

    static func isNewer(_ a: String, than b: String) -> Bool {
        guard let x = parse(a), let y = parse(b) else { return false }
        return y.lexicographicallyPrecedes(x)
    }
}

/// 모델을 올리면 메모리가 모자랄 것 같을 때 (필요량, 쓸 수 있는 양)을 MB로 돌려준다. Rust 쪽 `vram_shortage`와 같은 어림식이다.
func memoryShortage(modelBytes: UInt64, totalMb: UInt64?, usedMb: UInt64, reclaimMb: UInt64) -> (need: UInt64, free: UInt64)? {
    guard modelBytes > 0, let totalMb, totalMb > 0 else { return nil }
    let need = modelBytes / 1_048_576 * 11 / 10 + 512
    let kept = usedMb > reclaimMb ? usedMb - reclaimMb : 0
    let free = totalMb > kept ? totalMb - kept : 0
    return need > free ? (need, free) : nil
}

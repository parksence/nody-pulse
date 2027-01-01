import AppKit
import Darwin
import Foundation
import SwiftUI

// MARK: - Data Models

enum LlmState: String {
    case loaded = "LOADED"
    case loading = "LOADING"
    case idle = "IDLE"
    case offline = "OFFLINE"
}

struct InstalledModel: Identifiable, Equatable {
    var id: String { name }
    let name: String
    let sizeBytes: UInt64
    let quant: String

    var sizeGbText: String {
        sizeBytes > 0 ? String(format: "%.1f GB", Double(sizeBytes) / 1_073_741_824.0) : "-"
    }
}

struct PulseState {
    var cpuPct: Int = 0
    var ramPct: Int = 0
    var ramUsedGb: Double = 0
    var ramTotalGb: Double = 0
    var selfRamMb: Double = 0
    var llmState: LlmState = .offline
    var provider: String = "OLLAMA"
    var activeModel: String? = nil
    var vramUsedGb: Double = 0
    var ttlText: String = "—"
    var installed: [InstalledModel] = []
}

// MARK: - Native macOS Mach Kernel Telemetry (Zero Process Spawning!)

final class MacTelemetry {
    private var prevUser: UInt64 = 0
    private var prevSystem: UInt64 = 0
    private var prevIdle: UInt64 = 0
    private var prevNice: UInt64 = 0

    func sampleCpuPct() -> Int {
        var count = mach_msg_type_number_t(MemoryLayout<host_cpu_load_info_data_t>.stride / MemoryLayout<integer_t>.stride)
        var info = host_cpu_load_info()
        let kr = withUnsafeMutablePointer(to: &info) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { intPtr in
                host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, intPtr, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return 0 }
        let user = UInt64(info.cpu_ticks.0)
        let sys = UInt64(info.cpu_ticks.1)
        let idle = UInt64(info.cpu_ticks.2)
        let nice = UInt64(info.cpu_ticks.3)

        let dUser = user &- prevUser
        let dSys = sys &- prevSystem
        let dIdle = idle &- prevIdle
        let dNice = nice &- prevNice
        prevUser = user; prevSystem = sys; prevIdle = idle; prevNice = nice

        let total = dUser + dSys + dIdle + dNice
        guard total > 0 else { return 0 }
        return min(100, Int(((dUser + dSys + dNice) * 100) / total))
    }

    func sampleMemory() -> (pct: Int, usedGb: Double, totalGb: Double) {
        let totalBytes = ProcessInfo.processInfo.physicalMemory
        let totalGb = Double(totalBytes) / 1_073_741_824.0

        var vmStat = vm_statistics64()
        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64_data_t>.stride / MemoryLayout<integer_t>.stride)
        let kr = withUnsafeMutablePointer(to: &vmStat) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { intPtr in
                host_statistics64(mach_host_self(), HOST_VM_INFO64, intPtr, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return (0, 0, totalGb) }
        let pageSize = UInt64(vm_kernel_page_size)
        let usedBytes = (UInt64(vmStat.active_count) + UInt64(vmStat.wire_count) + UInt64(vmStat.compressor_page_count)) * pageSize
        let usedGb = min(totalGb, Double(usedBytes) / 1_073_741_824.0)
        let pct = totalGb > 0 ? min(100, Int((usedGb / totalGb) * 100.0)) : 0
        return (pct, usedGb, totalGb)
    }

    func sampleSelfRamMb() -> Double {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.stride / MemoryLayout<natural_t>.stride)
        let kr = withUnsafeMutablePointer(to: &info) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { intPtr in
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), intPtr, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return 0 }
        return Double(info.phys_footprint) / 1_048_576.0
    }
}

// MARK: - Store & Ollama / LM Studio Keep-Alive Client

@MainActor
final class PulseStore: ObservableObject {
    @Published var state = PulseState()
    @Published var compact = false
    @Published var pinned = true
    @Published var modelMenuOpen = false

    let ollamaUrl: String
    private let telemetry = MacTelemetry()
    private let session: URLSession
    private var timer: Timer?
    private var failCount = 0
    private var lastLlmCheck = Date.distantPast
    var onStatusUpdate: ((String) -> Void)?

    init() {
        self.ollamaUrl = ProcessInfo.processInfo.environment["OLLAMA_URL"] ?? "http://127.0.0.1:11434"
        let cfg = URLSessionConfiguration.ephemeral
        cfg.timeoutIntervalForRequest = 0.6
        cfg.timeoutIntervalForResource = 2.0
        self.session = URLSession(configuration: cfg)
    }

    func start() {
        poll(forceLlm: true)
        timer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.poll(forceLlm: false)
            }
        }
    }

    func poll(forceLlm: Bool) {
        let cpu = telemetry.sampleCpuPct()
        let mem = telemetry.sampleMemory()
        let selfMb = telemetry.sampleSelfRamMb()

        state.cpuPct = cpu
        state.ramPct = mem.pct
        state.ramUsedGb = mem.usedGb
        state.ramTotalGb = mem.totalGb
        state.selfRamMb = selfMb

        let backoffSec = min(20.0, 3.0 * pow(2.0, Double(min(failCount, 3))))
        if forceLlm || Date().timeIntervalSince(lastLlmCheck) >= backoffSec {
            lastLlmCheck = Date()
            Task { await pollLlm() }
        } else {
            notifyMenuBar()
        }
    }

    private func notifyMenuBar() {
        let llmTag: String
        switch state.llmState {
        case .loaded: llmTag = "LLM ON"
        case .loading: llmTag = "LOAD"
        case .idle: llmTag = "IDLE"
        case .offline: llmTag = "OFF"
        }
        onStatusUpdate?("\(llmTag) · CPU \(state.cpuPct)%")
    }

    private func pollLlm() async {
        guard let psUrl = URL(string: "\(ollamaUrl)/api/ps") else { return }
        do {
            let (data, resp) = try await session.data(from: psUrl)
            guard (resp as? HTTPURLResponse)?.statusCode == 200 else { throw URLError(.badServerResponse) }
            failCount = 0

            var installed: [InstalledModel] = []
            if let tagsUrl = URL(string: "\(ollamaUrl)/api/tags"),
               let (tData, _) = try? await session.data(from: tagsUrl),
               let tObj = try? JSONSerialization.jsonObject(with: tData) as? [String: Any],
               let arr = tObj["models"] as? [[String: Any]] {
                installed = arr.compactMap { m in
                    guard let name = m["name"] as? String else { return nil }
                    let size = (m["size"] as? NSNumber)?.uint64Value ?? 0
                    let quant = (m["details"] as? [String: Any])?["quantization_level"] as? String ?? "LOCAL"
                    return InstalledModel(name: name, sizeBytes: size, quant: quant)
                }.sorted { $0.name < $1.name }
            }

            if let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
               let models = obj["models"] as? [[String: Any]],
               let first = models.first,
               let name = first["name"] as? String {
                let bytes = (first["size_vram"] as? NSNumber)?.uint64Value ?? (first["size"] as? NSNumber)?.uint64Value ?? 0
                state.provider = "OLLAMA"
                state.llmState = .loaded
                state.activeModel = name
                state.vramUsedGb = Double(bytes) / 1_073_741_824.0
                state.ttlText = "Active"
                state.installed = installed
            } else {
                state.provider = "OLLAMA"
                state.llmState = .idle
                state.activeModel = nil
                state.vramUsedGb = 0
                state.ttlText = "설치 \(installed.count)개"
                state.installed = installed
            }
            notifyMenuBar()
        } catch {
            failCount = min(failCount + 1, 6)
            state.llmState = .offline
            state.activeModel = nil
            state.vramUsedGb = 0
            state.ttlText = "포트 닫힘"
            notifyMenuBar()
        }
    }

    func switchModel(to model: String) {
        let prev = state.activeModel
        modelMenuOpen = false
        state.llmState = .loading
        state.activeModel = model
        notifyMenuBar()

        Task {
            if let prev = prev, prev != model {
                await sendGenerate(model: prev, keepAlive: 0)
            }
            await sendGenerate(model: model, keepAlive: "15m")
            await pollLlm()
        }
    }

    func unloadCurrent() {
        guard let cur = state.activeModel else { return }
        Task {
            await sendGenerate(model: cur, keepAlive: 0)
            await pollLlm()
        }
    }

    func toggleOllama() {
        if state.llmState == .offline {
            let p = Process()
            // Finder에서 띄운 앱의 PATH에는 Homebrew 경로가 없으므로 설치 위치를 직접 찾는다.
            let candidates = [
                "/opt/homebrew/bin/ollama",
                "/usr/local/bin/ollama",
                "/Applications/Ollama.app/Contents/Resources/ollama",
            ]
            guard let bin = candidates.first(where: FileManager.default.isExecutableFile(atPath:)) else {
                state.ttlText = "Ollama 미설치"
                return
            }
            p.executableURL = URL(fileURLWithPath: bin)
            p.arguments = ["serve"]
            try? p.run()
        } else {
            let p = Process()
            p.executableURL = URL(fileURLWithPath: "/usr/bin/pkill")
            p.arguments = ["-f", "ollama serve"]
            try? p.run()
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { [weak self] in
            self?.failCount = 0
            self?.poll(forceLlm: true)
        }
    }

    private func sendGenerate(model: String, keepAlive: Any) async {
        guard let url = URL(string: "\(ollamaUrl)/api/generate") else { return }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.timeoutInterval = 90
        let body: [String: Any] = ["model": model, "prompt": "", "stream": false, "keep_alive": keepAlive]
        req.httpBody = try? JSONSerialization.data(withJSONObject: body)
        _ = try? await URLSession.shared.data(for: req)
    }
}

// MARK: - SwiftUI Native Glass Widget View (Matches v3 Mockup)

struct PulseWidgetView: View {
    @ObservedObject var store: PulseStore
    var onTogglePin: (Bool) -> Void
    var onHide: () -> Void

    var body: some View {
        VStack(spacing: 10) {
            headerBar
            llmCard
            metricsRow
            footerRow
        }
        .padding(12)
        .frame(width: store.compact ? 268 : 336)
        .background(VisualEffectBg())
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Color.white.opacity(0.12), lineWidth: 1))
        .cornerRadius(14)
    }

    private var headerBar: some View {
        HStack {
            Circle()
                .fill(statusColor)
                .frame(width: 7, height: 7)
            Text("Nody Pulse")
                .font(.system(size: 12.5, weight: .bold))
                .foregroundColor(.white)
            Spacer()
            Button(store.compact ? "Full" : "Mini") {
                store.compact.toggle()
                store.modelMenuOpen = false
            }
            .buttonStyle(PillBtnStyle(active: store.compact))
            Button("Pin") {
                store.pinned.toggle()
                onTogglePin(store.pinned)
            }
            .buttonStyle(PillBtnStyle(active: store.pinned))
            Button("×") { onHide() }
                .buttonStyle(PillBtnStyle(active: false))
        }
    }

    private var llmCard: some View {
        let modelTitle = store.state.activeModel
            ?? (store.state.llmState == .offline ? "로컬 LLM 중지됨" : "로드된 모델 없음")
        let vramLabel = store.state.vramUsedGb > 0
            ? String(format: "Unified %.1f GB", store.state.vramUsedGb)
            : store.state.ttlText

        return VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("LOCAL LLM · \(store.state.provider) (:11434)")
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundColor(Color.white.opacity(0.6))
                Spacer()
                Text(store.state.llmState.rawValue)
                    .font(.system(size: 10, weight: .bold, design: .monospaced))
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(statusColor.opacity(0.18))
                    .foregroundColor(statusColor)
                    .clipShape(Capsule())
            }

            HStack {
                Text(modelTitle)
                    .font(.system(size: 12, weight: .bold, design: .monospaced))
                    .foregroundColor(.white)
                    .lineLimit(1)
                Spacer()
                if !store.compact {
                    Button(store.modelMenuOpen ? "닫기 ▴" : "모델 변경 ▾") {
                        store.modelMenuOpen.toggle()
                    }
                    .buttonStyle(PillBtnStyle(active: true))
                }
            }

            if store.modelMenuOpen && !store.compact {
                modelPickerMenu
            }

            HStack {
                Text(vramLabel)
                Spacer()
                Text(store.state.ttlText)
            }
            .font(.system(size: 10.5, design: .monospaced))
            .foregroundColor(Color.white.opacity(0.55))

            if !store.compact {
                HStack(spacing: 6) {
                    if store.state.llmState == .loaded {
                        Button("모델 언로드") { store.unloadCurrent() }
                            .buttonStyle(ActionBtnStyle(danger: true))
                    }
                    Button(store.state.llmState == .offline ? "Ollama 시작" : "서버 중지") {
                        store.toggleOllama()
                    }
                    .buttonStyle(ActionBtnStyle(danger: false))
                }
                .padding(.top, 2)
            }
        }
        .padding(10)
        .background(Color.black.opacity(0.35))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.white.opacity(0.09), lineWidth: 1))
        .cornerRadius(10)
    }

    private var modelPickerMenu: some View {
        VStack(spacing: 4) {
            if store.state.installed.isEmpty {
                Text("감지된 설치 모델이 없습니다")
                    .font(.system(size: 11))
                    .foregroundColor(.secondary)
                    .padding(.vertical, 4)
            } else {
                ForEach(store.state.installed.prefix(6)) { m in
                    let isAct = store.state.activeModel == m.name
                    Button {
                        store.switchModel(to: m.name)
                    } label: {
                        HStack {
                            Text(m.name)
                                .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                .lineLimit(1)
                            Spacer()
                            Text(isAct ? "● 활성" : m.sizeGbText)
                                .font(.system(size: 10.5, design: .monospaced))
                                .foregroundColor(isAct ? .green : Color.white.opacity(0.6))
                        }
                        .padding(.horizontal, 8)
                        .padding(.vertical, 5)
                        .background(isAct ? Color.blue.opacity(0.24) : Color.white.opacity(0.05))
                        .cornerRadius(6)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        .padding(6)
        .background(Color.black.opacity(0.45))
        .cornerRadius(8)
    }

    private var metricsRow: some View {
        let ramSub = store.compact ? nil : String(format: "%.1f/%.0fG", store.state.ramUsedGb, store.state.ramTotalGb)
        return HStack(spacing: 7) {
            MetricBox(title: "CPU", value: "\(store.state.cpuPct)%", pct: Double(store.state.cpuPct), color: .blue, sub: store.compact ? nil : "Mach direct")
            MetricBox(title: "RAM", value: "\(store.state.ramPct)%", pct: Double(store.state.ramPct), color: .green, sub: ramSub)
        }
    }

    private var footerRow: some View {
        HStack {
            Text(String(format: "Self: %.1f MB · No WebView", store.state.selfRamMb))
                .foregroundColor(Color(red: 0.22, green: 0.74, blue: 0.97))
            Spacer()
            Text("Mach · AppKit")
                .foregroundColor(Color.white.opacity(0.45))
        }
        .font(.system(size: 10, design: .monospaced))
    }

    private var statusColor: Color {
        switch store.state.llmState {
        case .loaded: return .green
        case .loading: return .cyan
        case .idle: return .orange
        case .offline: return .gray
        }
    }
}

struct MetricBox: View {
    let title: String
    let value: String
    let pct: Double
    let color: Color
    let sub: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack {
                Text(title).font(.system(size: 10.5, weight: .semibold)).foregroundColor(Color.white.opacity(0.6))
                Spacer()
                Text(value).font(.system(size: 12.5, weight: .bold, design: .monospaced)).foregroundColor(.white)
            }
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.white.opacity(0.09))
                    Capsule().fill(color).frame(width: max(3, geo.size.width * min(1, pct / 100.0)))
                }
            }
            .frame(height: 4)
            if let sub = sub {
                Text(sub).font(.system(size: 10, design: .monospaced)).foregroundColor(Color.white.opacity(0.45))
            }
        }
        .padding(8)
        .background(Color.black.opacity(0.32))
        .overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.white.opacity(0.08), lineWidth: 1))
        .cornerRadius(9)
    }
}

struct PillBtnStyle: ButtonStyle {
    let active: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 10.5, weight: .semibold))
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(active ? Color.blue.opacity(0.28) : Color.white.opacity(0.08))
            .foregroundColor(active ? Color(red: 0.58, green: 0.77, blue: 0.99) : .white)
            .cornerRadius(6)
    }
}

struct ActionBtnStyle: ButtonStyle {
    let danger: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 11, weight: .semibold))
            .frame(maxWidth: .infinity)
            .padding(.vertical, 5)
            .background(danger ? Color.red.opacity(0.18) : Color.white.opacity(0.08))
            .foregroundColor(danger ? Color(red: 0.99, green: 0.64, blue: 0.69) : .white)
            .cornerRadius(7)
    }
}

struct VisualEffectBg: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let v = NSVisualEffectView()
        v.material = .hudWindow
        v.blendingMode = .behindWindow
        v.state = .active
        return v
    }
    func updateNSView(_ nsView: NSVisualEffectView, context: Context) {}
}

// MARK: - AppDelegate (Menu Bar Status Item + Floating Glass Panel)

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var statusItem: NSStatusItem!
    private var panel: NSPanel!
    private let store = PulseStore()

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)

        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let btn = statusItem.button {
            btn.title = "● Nody Pulse"
            btn.action = #selector(togglePanel)
            btn.target = self
        }

        let content = PulseWidgetView(
            store: store,
            onTogglePin: { [weak self] pinned in
                self?.panel.level = pinned ? .floating : .normal
            },
            onHide: { [weak self] in
                self?.panel.orderOut(nil)
            }
        )

        let hosting = NSHostingView(rootView: content)
        hosting.translatesAutoresizingMaskIntoConstraints = false

        panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 336, height: 290),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.level = .floating
        panel.isMovableByWindowBackground = true
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.contentView = hosting

        if let screen = NSScreen.main {
            let f = screen.visibleFrame
            panel.setFrameOrigin(NSPoint(x: f.maxX - 356, y: f.maxY - 320))
        }

        store.onStatusUpdate = { [weak self] text in
            self?.statusItem.button?.title = "● \(text)"
        }
        store.start()
        panel.orderFront(nil)
    }

    @objc private func togglePanel() {
        if panel.isVisible {
            panel.orderOut(nil)
        } else {
            store.poll(forceLlm: true)
            panel.orderFront(nil)
        }
    }
}

MainActor.assumeIsolated {
    let app = NSApplication.shared
    let delegate = AppDelegate()
    app.delegate = delegate
    app.run()
}

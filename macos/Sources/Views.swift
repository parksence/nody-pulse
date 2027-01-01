import SwiftUI

extension LlmState {
    var color: Color {
        switch self {
        case .loaded: return Color(red: 0.13, green: 0.77, blue: 0.37)
        case .loading: return Color(red: 0.22, green: 0.74, blue: 0.97)
        case .idle: return Color(red: 0.98, green: 0.75, blue: 0.14)
        case .offline: return Color(red: 0.58, green: 0.64, blue: 0.72)
        }
    }
}

private let dim = Color.white.opacity(0.6)
private func gb(_ mb: UInt64) -> Double { Double(mb) / 1024 }

struct WidgetView: View {
    @ObservedObject var store: Store
    var onPin: () -> Void
    var onHide: () -> Void

    private var node: NodeState { store.node }
    private var llm: LlmSnapshot { node.llm }

    var body: some View {
        VStack(spacing: 10) {
            header
            if let remote = store.remote { tabs(remote) }
            llmCard
            metrics
            footer
        }
        .padding(12)
        .frame(width: store.compact ? 268 : 336)
        .fixedSize(horizontal: false, vertical: true)
        .background(Color(red: 0.055, green: 0.075, blue: 0.114).opacity(0.72))
        .background(Glass())
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Color.white.opacity(0.12)))
        .environment(\.colorScheme, .dark)
    }

    private var header: some View {
        HStack(spacing: 6) {
            Circle().fill(llm.state.color).frame(width: 7, height: 7)
            Text("Nody Pulse").font(.system(size: 12.5, weight: .bold)).foregroundColor(.white)
            Spacer()
            Button(store.compact ? "Full" : "Mini") {
                store.compact.toggle()
                store.menuOpen = false
            }.buttonStyle(Pill(active: store.compact))
            Button("Pin") {
                store.pinned.toggle()
                onPin()
            }.buttonStyle(Pill(active: store.pinned))
            Button("×", action: onHide).buttonStyle(Pill(active: false)).accessibilityLabel("숨기기")
        }
    }

    private func tabs(_ remote: NodeState) -> some View {
        HStack(spacing: 6) {
            ForEach([(NodeKind.local, store.local.name), (.remote, remote.name)], id: \.1) { kind, name in
                Button {
                    store.active = kind
                    store.gpuIndex = 0
                    store.menuOpen = false
                } label: { Text(name).lineLimit(1).frame(maxWidth: .infinity) }
                    .buttonStyle(Pill(active: store.active == kind))
            }
        }
    }

    private var title: String {
        switch llm.state {
        case .loaded, .loading: return llm.title ?? ""
        case .idle: return "로드된 모델 없음"
        case .offline: return node.online ? "실행 중인 LLM 없음" : "장비에 연결되지 않음"
        }
    }

    private var memoryText: String {
        if llm.vramUsedMb > 0 {
            if store.active == .remote, let total = node.hw.vramTotalMb {
                return String(format: "VRAM %.1f / %.1f GB", gb(llm.vramUsedMb), gb(total))
            }
            return String(format: "통합 메모리 %.1f GB", gb(llm.vramUsedMb))
        }
        return llm.state == .offline ? "Ollama·LM Studio·llama.cpp·vLLM 확인 중" : "설치 모델 \(llm.installed.count)개"
    }

    private var llmCard: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                Text(llm.endpointLabel).font(.system(size: 10.5, weight: .semibold)).foregroundColor(dim).lineLimit(1)
                Spacer()
                Text(llm.state.badge)
                    .font(.system(size: 10, weight: .bold))
                    .padding(.horizontal, 7).padding(.vertical, 2)
                    .background(llm.state.color.opacity(0.18))
                    .foregroundColor(llm.state.color)
                    .clipShape(Capsule())
            }
            HStack {
                Text(title).font(.system(size: 12, weight: .bold, design: .monospaced)).foregroundColor(.white).lineLimit(1)
                Spacer()
                if !store.compact {
                    Button(store.menuOpen ? "닫기 ▴" : "모델 변경 ▾") { store.menuOpen.toggle() }.buttonStyle(Pill(active: true))
                }
            }
            if store.menuOpen && !store.compact { picker }
            if let notice = node.visibleNotice {
                Text(notice).font(.system(size: 10.5)).foregroundColor(Color(red: 0.99, green: 0.64, blue: 0.69))
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                HStack {
                    Text(memoryText)
                    Spacer()
                    if llm.state == .loaded { Text(llm.loaded.first?.ttlLabel ?? "") }
                }
                .font(.system(size: 10.5)).foregroundColor(dim).lineLimit(1)
            }
            if !store.compact {
                HStack(spacing: 6) {
                    if llm.state == .loaded && llm.canUnload {
                        Button("모델 내리기") { store.unloadAll() }.buttonStyle(Wide(danger: true))
                    }
                    if store.active == .local {
                        Button(llm.ollamaOnline ? "Ollama 중지" : "Ollama 시작") { store.toggleOllama() }.buttonStyle(Wide(danger: false))
                    }
                }
            }
        }
        .card()
    }

    private var picker: some View {
        let rows = llm.installed
        return ScrollView {
            VStack(spacing: 4) {
                if rows.isEmpty {
                    Text("바꿀 수 있는 설치 모델이 없습니다").font(.system(size: 11)).foregroundColor(dim).padding(6)
                }
                ForEach(rows) { m in
                    let on = llm.isLoaded(m)
                    Button { store.pick(m) } label: {
                        HStack {
                            Text(m.name).font(.system(size: 11, weight: .semibold, design: .monospaced)).lineLimit(1)
                            Spacer()
                            Text(on ? "● 활성" : m.sizeText).font(.system(size: 10.5)).foregroundColor(on ? .green : dim)
                        }
                        .foregroundColor(.white)
                        .padding(.horizontal, 8).frame(height: 27)
                        .background(on ? Color.blue.opacity(0.26) : Color.white.opacity(0.05))
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                        .contentShape(Rectangle())
                    }.buttonStyle(.plain)
                }
            }
        }
        .frame(height: CGFloat(min(max(rows.count, 1), 5)) * 31 - 4)
    }

    private var metrics: some View {
        let hw = node.hw
        let points = { (f: @escaping (Sample) -> Int?) -> [CGPoint] in
            guard let last = node.history.last?.at else { return [] }
            return node.history.compactMap { s in
                f(s).map { CGPoint(x: 1 - last.timeIntervalSince(s.at) / NodeState.historySeconds, y: Double(min($0, 100)) / 100) }
            }
        }
        return HStack(spacing: 7) {
            Metric(title: "CPU", pct: hw.cpuPct, sub: hw.cpuSub, points: points { $0.cpu }, color: .blue, compact: store.compact)
            Metric(title: "RAM", pct: hw.ramPct, sub: String(format: "%.1f/%.0fG", gb(hw.ramUsedMb), gb(hw.ramTotalMb)),
                   points: points { $0.ram }, color: .green, compact: store.compact)
            if !hw.gpus.isEmpty {
                let i = store.gpuIndex % hw.gpus.count
                let g = hw.gpus[i]
                Metric(title: hw.gpus.count > 1 ? "GPU \(i + 1)/\(hw.gpus.count)" : "GPU", pct: g.pct, sub: gpuSub(g),
                       points: points { $0.gpus.indices.contains(i) ? $0.gpus[i] : nil }, color: .purple, compact: store.compact)
                    .onTapGesture { store.gpuIndex = (i + 1) % hw.gpus.count }
            }
        }
    }

    private func gpuSub(_ g: GpuInfo) -> String {
        let used = g.vramUsedMb.map { String(format: "%.1fG", gb($0)) }
        return [g.tempC.map { "\($0)°C" }, used].compactMap { $0 }.joined(separator: " · ")
    }

    private var footer: some View {
        HStack {
            Text(String(format: "Self %.1f MB", store.selfMb)).foregroundColor(LlmState.loading.color)
            Spacer()
            if store.update != nil {
                Link("새 버전 받기", destination: Version.releases)
            } else if !node.hw.gpus.isEmpty {
                Text(node.hw.gpus[store.gpuIndex % node.hw.gpus.count].name).foregroundColor(dim).lineLimit(1)
            }
        }
        .font(.system(size: 10, design: .monospaced))
    }
}

struct Metric: View {
    let title: String
    let pct: Int?
    let sub: String
    let points: [CGPoint]
    let color: Color
    let compact: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack {
                Text(title).font(.system(size: 10.5, weight: .semibold)).foregroundColor(dim)
                Spacer()
                Text(pct.map { "\($0)%" } ?? "N/A").font(.system(size: 12.5, weight: .bold, design: .monospaced)).foregroundColor(.white)
            }
            .lineLimit(1)
            if !compact {
                ZStack {
                    Graph(points: points, closed: true).fill(color.opacity(0.2))
                    Graph(points: points, closed: false).stroke(color, lineWidth: 1.4)
                }
                .frame(height: 32)
                Text(sub).font(.system(size: 10, design: .monospaced)).foregroundColor(dim).lineLimit(1)
            }
        }
        .card(padding: 8)
        .contentShape(Rectangle())
    }
}

/// 최근 5분 그래프. 점은 0~1로 정규화되어 있고 x=1이 지금이다.
struct Graph: Shape {
    let points: [CGPoint]
    let closed: Bool

    func path(in r: CGRect) -> Path {
        var p = Path()
        let at = points.map { CGPoint(x: r.minX + r.width * $0.x, y: r.maxY - r.height * $0.y) }
        guard let first = at.first, let last = at.last else { return p }
        p.addLines(at)
        if closed {
            p.addLine(to: CGPoint(x: last.x, y: r.maxY))
            p.addLine(to: CGPoint(x: first.x, y: r.maxY))
            p.closeSubpath()
        }
        return p
    }
}

extension View {
    func card(padding: CGFloat = 10) -> some View {
        self.padding(padding)
            .background(Color.black.opacity(0.32))
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.white.opacity(0.09)))
    }
}

struct Pill: ButtonStyle {
    let active: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 10.5, weight: .semibold))
            .padding(.horizontal, 7).padding(.vertical, 4)
            .background(active ? Color.blue.opacity(0.28) : Color.white.opacity(configuration.isPressed ? 0.16 : 0.08))
            .foregroundColor(active ? Color(red: 0.58, green: 0.77, blue: 0.99) : .white)
            .clipShape(RoundedRectangle(cornerRadius: 6))
            .contentShape(Rectangle())
    }
}

struct Wide: ButtonStyle {
    let danger: Bool
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 11, weight: .semibold))
            .frame(maxWidth: .infinity).padding(.vertical, 6)
            .background((danger ? Color.red : .white).opacity(configuration.isPressed ? 0.26 : danger ? 0.18 : 0.08))
            .foregroundColor(danger ? Color(red: 0.99, green: 0.64, blue: 0.69) : .white)
            .clipShape(RoundedRectangle(cornerRadius: 7))
            .contentShape(Rectangle())
    }
}

struct Glass: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let v = NSVisualEffectView()
        v.material = .hudWindow
        v.blendingMode = .behindWindow
        v.state = .active
        return v
    }

    func updateNSView(_ v: NSVisualEffectView, context: Context) {}
}

struct SettingsView: View {
    @AppStorage(Key.ollamaURL) private var ollama = ""
    @AppStorage(Key.lmStudioURL) private var lmStudio = ""
    @AppStorage(Key.lmStudioToken) private var lmToken = ""
    @AppStorage(Key.llamaCppURL) private var llama = ""
    @AppStorage(Key.vllmURL) private var vllm = ""
    @AppStorage(Key.remoteName) private var remoteName = ""
    @AppStorage(Key.remoteURL) private var remoteURL = ""
    @AppStorage(Key.remoteToken) private var remoteToken = ""
    @AppStorage(Key.swapUnload) private var swap = true
    @AppStorage(Key.checkUpdates) private var updates = true
    @State private var login = LoginItem.isOn
    @State private var loginError: String?

    var body: some View {
        Form {
            Section("로컬 LLM") {
                TextField("Ollama", text: $ollama)
                TextField("LM Studio", text: $lmStudio)
                SecureField("LM Studio 토큰 (선택)", text: $lmToken)
                TextField("llama.cpp", text: $llama)
                TextField("vLLM", text: $vllm)
                Toggle("모델을 바꿀 때 기존 모델을 먼저 내리기", isOn: $swap)
            }
            Section("원격 에이전트") {
                TextField("이름", text: $remoteName)
                TextField("주소", text: $remoteURL, prompt: Text("http://100.x.y.z:19434"))
                SecureField("토큰", text: $remoteToken)
            }
            Section("앱") {
                Toggle("로그인할 때 함께 실행", isOn: $login)
                    .onChange(of: login) { on in
                        loginError = LoginItem.set(on)
                        if loginError != nil { login = LoginItem.isOn }
                    }
                if let loginError { Text(loginError).foregroundColor(.red).font(.caption) }
                Toggle("하루에 한 번 새 버전 확인하기", isOn: $updates)
            }
            Text("바꾸면 몇 초 안에 바로 반영됩니다.").font(.caption).foregroundColor(.secondary)
        }
        .formStyle(.grouped)
        .frame(width: 440, height: 560)
    }
}

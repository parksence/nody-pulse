import SwiftUI

/// Windows 위젯과 같은 색. 시스템의 밝은·어두운 모드를 따라 바뀐다.
enum Palette {
    static let bg = dynamic(0xF1F3F6, 0x15171B)
    static let card = dynamic(0xFFFFFF, 0x202329)
    static let text = dynamic(0x191F28, 0xF3F5F8)
    static let sub = dynamic(0x4E5866, 0xAEB6C2)
    static let dim = dynamic(0x616B79, 0x8C95A3)
    static let fill = dynamic(0xECEFF3, 0x2E323A)
    static let fillHover = dynamic(0xE0E4EA, 0x3A3F49)
    static let track = dynamic(0xE3E7ED, 0x202329)
    static let thumb = dynamic(0xFFFFFF, 0x3A3F49)
    static let accent = dynamic(0x1F6FF2, 0x2A6DE0)
    static let accentHover = dynamic(0x185CCB, 0x3B7DEC)
    static let accentSoft = dynamic(0xE6F0FF, 0x1B2C4A)
    static let accentText = dynamic(0x185CCB, 0x86B4FF)
    static let danger = dynamic(0xD92D3A, 0xFF7A82)
    static let good = dynamic(0x12A150, 0x35C773)
    static let wait = dynamic(0xD98300, 0xF2A53A)
    static let edge = dynamic(0xD5DAE1, 0x343943)

    private static func dynamic(_ light: Int, _ dark: Int) -> Color {
        Color(nsColor: NSColor(name: nil) { $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? rgb(dark) : rgb(light) })
    }

    private static func rgb(_ v: Int) -> NSColor {
        let c = { (shift: Int) in CGFloat((v >> shift) & 0xFF) / 255 }
        return NSColor(srgbRed: c(16), green: c(8), blue: c(0), alpha: 1)
    }
}

extension LlmState {
    var color: Color {
        switch self {
        case .loaded: return Palette.good
        case .loading: return Palette.accent
        case .idle: return Palette.wait
        case .offline: return Palette.dim
        }
    }
}

private func gb(_ mb: UInt64) -> Double { Double(mb) / 1024 }
/// 이 수까지는 탭으로 나란히 두고, 넘으면 목록에서 고르게 한다.
private let maxTabs = 3

struct WidgetActions {
    var pin: () -> Void = {}
    var hide: () -> Void = {}
    var settings: () -> Void = {}
    var update: () -> Void = {}
}

struct WidgetView: View {
    @ObservedObject var store: Store
    var actions = WidgetActions()

    private var node: NodeState { store.node }
    private var llm: LlmSnapshot { node.llm }
    private var sheetOpen: Bool { store.sheet != .none && !store.compact }

    var body: some View {
        VStack(spacing: 0) {
            header
            ZStack(alignment: .bottom) {
                VStack(spacing: 8) {
                    banner
                    if !store.remotes.isEmpty { deviceBar }
                    llmCard
                    metrics
                    if !store.compact { footer }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, store.compact ? 12 : 0)
                if sheetOpen {
                    Color.black.opacity(0.4).onTapGesture { store.sheet = .none }
                    switch store.sheet {
                    case .models: ModelSheet(store: store)
                    case .devices: DeviceSheet(store: store)
                    case .none: EmptyView()
                    }
                }
            }
        }
        .foregroundColor(Palette.text)
        .frame(width: store.compact ? 288 : 344)
        .fixedSize(horizontal: false, vertical: true)
        .background(Palette.bg)
        .clipShape(RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Palette.edge))
    }

    private var header: some View {
        HStack(spacing: 2) {
            Text("Nody Pulse").font(.system(size: 14, weight: .semibold))
            Spacer()
            IconButton(symbol: "gearshape", label: "설정", action: actions.settings)
            IconButton(
                symbol: store.compact ? "arrow.up.left.and.arrow.down.right" : "arrow.down.right.and.arrow.up.left",
                label: store.compact ? "자세히 보기" : "간단히 보기"
            ) {
                store.compact.toggle()
                store.sheet = .none
            }
            IconButton(symbol: store.pinned ? "pin.fill" : "pin", label: store.pinned ? "항상 위 끄기" : "항상 위에 표시", on: store.pinned) {
                store.pinned.toggle()
                actions.pin()
            }
            IconButton(symbol: "minus", label: "숨기기", action: actions.hide)
        }
        .padding(.leading, 16).padding(.trailing, 10)
        .frame(height: 48)
    }

    @ViewBuilder private var banner: some View {
        switch store.update {
        case .none: EmptyView()
        case let .ready(tag): bannerRow("\(tag) 업데이트 준비 완료", "다시 시작")
        case let .manual(tag): bannerRow("새 버전 \(tag)", "내려받기")
        }
    }

    private func bannerRow(_ text: String, _ button: String) -> some View {
        HStack {
            Text(text).font(.system(size: 12.5, weight: .semibold)).foregroundColor(Palette.accentText).lineLimit(1)
            Spacer()
            Button(button, action: actions.update).buttonStyle(Filled(primary: true, height: 30)).fixedSize()
        }
        .padding(.leading, 14).padding(.trailing, 7).frame(height: 44)
        .background(Palette.accentSoft, in: RoundedRectangle(cornerRadius: 12))
    }

    @ViewBuilder private var deviceBar: some View {
        let nodes = store.allNodes
        if nodes.count > maxTabs {
            DeviceSelectorBar(name: node.name, online: node.online, count: nodes.count) {
                store.compact = false
                store.sheet = .devices
            }
        } else {
            HStack(spacing: 4) {
                ForEach(nodes, id: \.id) { item in
                    tab(item.id, item.node.name, online: item.id == .local ? nil : item.node.online)
                }
            }
            .padding(3).frame(height: 36)
            .background(Palette.track, in: RoundedRectangle(cornerRadius: 11))
        }
    }

    private func tab(_ which: ActiveNode, _ name: String, online: Bool?) -> some View {
        let on = store.active == which
        return Button {
            store.active = which
            store.gpuIndex = 0
            store.sheet = .none
        } label: {
            HStack(spacing: 6) {
                Text(name).font(.system(size: 12.5, weight: .semibold)).lineLimit(1)
                if let online { Circle().fill(online ? Palette.good : Palette.dim).frame(width: 6, height: 6) }
            }
            .foregroundColor(on ? Palette.text : Palette.sub)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(on ? Palette.thumb : .clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private var title: String {
        switch llm.state {
        case .loaded, .loading: return llm.title ?? ""
        case .idle: return "올려 둔 모델 없음"
        case .offline: return node.online ? "실행 중인 LLM 없음" : "장비에 연결되지 않음"
        }
    }

    private var detail: String {
        guard llm.vramUsedMb > 0 else {
            if llm.state != .offline { return "설치된 모델 \(llm.installed.count)개" }
            if !node.online { return node.error ?? "응답을 기다리는 중입니다" }
            return "Ollama, LM Studio, llama.cpp, vLLM을 찾고 있습니다"
        }
        var text = String(format: "통합 메모리 %.1fGB", gb(llm.vramUsedMb))
        if store.active != .local {
            text = String(format: "VRAM %.1f", gb(llm.vramUsedMb)) + (node.hw.vramTotalMb.map { String(format: " / %.1fGB", gb($0)) } ?? "GB")
        }
        if let ttl = llm.loaded.first?.ttlLabel, ttl.hasPrefix("~") { text += "  ·  \(ttl.dropFirst())까지 유지" }
        return text
    }

    private var llmCard: some View {
        VStack(alignment: .leading, spacing: store.compact ? 4 : 5) {
            HStack(spacing: 7) {
                Circle().fill(llm.state.color).frame(width: 8, height: 8)
                Text(llm.state.label).foregroundColor(Palette.sub)
                Spacer()
                Text(llm.servers).foregroundColor(Palette.dim).lineLimit(1)
            }
            .font(.system(size: 11.5))
            if let notice = node.visibleNotice, store.compact {
                Text(notice).font(.system(size: 12.5)).foregroundColor(Palette.danger).lineLimit(1)
            } else {
                Text(title).font(.system(size: store.compact ? 14 : 18, weight: .semibold)).lineLimit(1)
            }
            if !store.compact {
                if let notice = node.visibleNotice {
                    Text(notice).font(.system(size: 11.5)).foregroundColor(Palette.danger).lineLimit(3)
                        .fixedSize(horizontal: false, vertical: true)
                } else if !node.online && node.error != nil {
                    Text(detail).font(.system(size: 11.5)).foregroundColor(Palette.sub).lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    Text(detail).font(.system(size: 12.5)).foregroundColor(Palette.sub).lineLimit(1)
                }
                buttons.padding(.top, 9)
            }
        }
        .padding(.horizontal, 16).padding(.vertical, store.compact ? 10 : 15)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 14))
    }

    @ViewBuilder private var buttons: some View {
        switch llm.state {
        case .offline where store.active == .local:
            Button("Ollama 시작") { store.toggleOllama() }.buttonStyle(Filled(primary: true))
        case .offline:
            Button("연결 설정 열기", action: actions.settings).buttonStyle(Filled(primary: false))
        case .loading:
            Button("잠시만 기다려 주세요") {}.buttonStyle(Filled(primary: false)).disabled(true).opacity(0.7)
        case .loaded where llm.canUnload:
            HStack(spacing: 8) {
                Button("모델 변경") { store.sheet = .models }.buttonStyle(Filled(primary: true))
                Button("내리기") { store.unloadAll() }.buttonStyle(Filled(primary: false)).frame(width: 92)
            }
        default:
            Button("모델 선택") { store.sheet = .models }.buttonStyle(Filled(primary: true))
        }
    }

    private var metrics: some View {
        let hw = node.hw
        let points = { (f: @escaping (Sample) -> Int?) -> [CGPoint] in
            guard let last = node.history.last?.at else { return [] }
            return node.history.compactMap { s in
                f(s).map { CGPoint(x: 1 - last.timeIntervalSince(s.at) / NodeState.historySeconds, y: Double(min($0, 100)) / 100) }
            }
        }
        return HStack(spacing: 8) {
            Metric(title: "CPU", pct: hw.cpuPct, sub: hw.cpuSub.replacingOccurrences(of: " cores", with: "코어"),
                   points: points { $0.cpu }, compact: store.compact)
            Metric(title: "메모리", pct: hw.ramPct, sub: String(format: "%.1f / %.0fGB", gb(hw.ramUsedMb), gb(hw.ramTotalMb)),
                   points: points { $0.ram }, compact: store.compact)
            if !hw.gpus.isEmpty {
                let i = store.gpuIndex % hw.gpus.count
                let g = hw.gpus[i]
                Metric(title: hw.gpus.count > 1 ? "GPU \(i + 1)/\(hw.gpus.count)" : "GPU", pct: g.pct, sub: gpuSub(g),
                       points: points { $0.gpus.indices.contains(i) ? $0.gpus[i] : nil }, compact: store.compact)
                    .onTapGesture { store.gpuIndex = (i + 1) % hw.gpus.count }
            }
        }
    }

    private func gpuSub(_ g: GpuInfo) -> String {
        [g.tempC.map { "\($0)°C" }, g.vramUsedMb.map { String(format: "%.1fGB", gb($0)) }].compactMap { $0 }.joined(separator: " · ")
    }

    private var footer: some View {
        HStack {
            Text("v\(appVersion)  ·  위젯 \(Int(store.selfMb.rounded()))MB")
            Spacer()
            if !node.hw.gpus.isEmpty { Text(node.hw.gpus[store.gpuIndex % node.hw.gpus.count].name).lineLimit(1) }
        }
        .font(.system(size: 11)).foregroundColor(Palette.dim)
        .padding(.horizontal, 4).frame(height: 30).padding(.top, -4)
    }
}

private struct DeviceSelectorBar: View {
    let name: String
    let online: Bool
    let count: Int
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Circle().fill(online ? Palette.good : Palette.dim).frame(width: 7, height: 7)
                Text(name).font(.system(size: 12.5, weight: .semibold)).foregroundColor(Palette.text).lineLimit(1)
                Spacer()
                Text("장비 \(count)대").font(.system(size: 11.5)).foregroundColor(Palette.sub)
                Image(systemName: "chevron.down").font(.system(size: 11, weight: .semibold)).foregroundColor(Palette.sub)
            }
            .padding(.horizontal, 14).frame(height: 36)
            .background(hover ? Palette.fillHover : Palette.track, in: RoundedRectangle(cornerRadius: 11))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

/// 아래에서 올라온 장비 목록. 장비마다 지금 쓰는 모델과 사용률을 한눈에 보여 준다.
private struct DeviceSheet: View {
    @ObservedObject var store: Store

    var body: some View {
        let nodes = store.allNodes
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text("장비 선택").font(.system(size: 14, weight: .semibold))
                Spacer()
                Text("\(nodes.count)대").font(.system(size: 11.5)).foregroundColor(Palette.dim)
                IconButton(symbol: "xmark", label: "닫기") { store.sheet = .none }
            }
            .padding(.leading, 20).padding(.trailing, 14).frame(height: 50)
            ScrollView {
                VStack(spacing: 2) {
                    ForEach(nodes, id: \.id) { item in
                        DeviceRow(node: item.node, selected: item.id == store.active) {
                            store.active = item.id
                            store.gpuIndex = 0
                            store.sheet = .none
                        }
                    }
                }
                .padding(.horizontal, 10)
            }
            .frame(height: CGFloat(min(max(nodes.count, 1), 5)) * 40)
            .padding(.bottom, 10)
        }
        .background(Palette.card)
        .clipShape(RoundedRectangle(cornerRadius: 16))
    }
}

private struct DeviceRow: View {
    let node: NodeState
    let selected: Bool
    let pick: () -> Void
    @State private var hover = false

    private var info: String {
        guard node.online else { return "연결 안 됨" }
        let usage = node.hw.gpus.first?.pct.map { "GPU \($0)%" } ?? "CPU \(node.hw.cpuPct)%"
        switch node.llm.state {
        case .loaded: return "\(node.llm.title ?? "")  ·  \(usage)"
        default: return "\(node.llm.state.label)  ·  \(usage)"
        }
    }

    var body: some View {
        Button(action: pick) {
            HStack(spacing: 8) {
                Circle().fill(node.online ? node.llm.state.color : Palette.dim).frame(width: 7, height: 7)
                Text(node.name).font(.system(size: 12.5, weight: selected ? .semibold : .regular)).lineLimit(1)
                Spacer()
                Text(info).font(.system(size: 11.5)).foregroundColor(selected ? Palette.accentText : Palette.dim).lineLimit(1)
                if selected {
                    Image(systemName: "checkmark").font(.system(size: 11, weight: .semibold))
                }
            }
            .foregroundColor(selected ? Palette.accentText : Palette.text)
            .padding(.horizontal, 12).frame(height: 38)
            .background(selected ? Palette.accentSoft : hover ? Palette.fill : .clear, in: RoundedRectangle(cornerRadius: 10))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

/// 아래에서 올라온 모델 목록. 바깥을 누르면 닫힌다.
private struct ModelSheet: View {
    @ObservedObject var store: Store

    var body: some View {
        let llm = store.node.llm
        let models = llm.installed
        let severalServers = Set(models.map(\.provider)).count > 1
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text("모델 선택").font(.system(size: 14, weight: .semibold))
                Spacer()
                Text("\(models.count)개 설치됨").font(.system(size: 11.5)).foregroundColor(Palette.dim)
                IconButton(symbol: "xmark", label: "닫기") { store.sheet = .none }
            }
            .padding(.leading, 20).padding(.trailing, 14).frame(height: 50)
            ScrollView {
                VStack(spacing: 2) {
                    if models.isEmpty {
                        Text("바꿀 수 있는 설치 모델이 없습니다").font(.system(size: 12.5)).foregroundColor(Palette.dim).frame(height: 38)
                    }
                    ForEach(models) { m in
                        ModelRow(model: m, loaded: llm.isLoaded(m), showServer: severalServers) { store.pick(m) }
                    }
                }
                .padding(.horizontal, 10)
            }
            .frame(height: CGFloat(min(max(models.count, 1), 5)) * 40)
            .padding(.bottom, 10)
        }
        .background(Palette.card)
        .clipShape(RoundedRectangle(cornerRadius: 16))
    }
}

private struct ModelRow: View {
    let model: InstalledModel
    let loaded: Bool
    let showServer: Bool
    let pick: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: pick) {
            HStack(spacing: 8) {
                Text(model.name).font(.system(size: 12.5, weight: loaded ? .semibold : .regular)).lineLimit(1)
                Spacer()
                if loaded {
                    Text("사용 중").font(.system(size: 11.5))
                    Image(systemName: "checkmark").font(.system(size: 11, weight: .semibold))
                } else {
                    Text(showServer ? "\(model.provider.label)  ·  \(model.sizeText)" : model.sizeText)
                        .font(.system(size: 11.5)).foregroundColor(Palette.dim).lineLimit(1).fixedSize()
                }
            }
            .foregroundColor(loaded ? Palette.accentText : Palette.text)
            .padding(.horizontal, 12).frame(height: 38)
            .background(loaded ? Palette.accentSoft : hover ? Palette.fill : .clear, in: RoundedRectangle(cornerRadius: 10))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

private struct Metric: View {
    let title: String
    let pct: Int?
    let sub: String
    let points: [CGPoint]
    let compact: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.system(size: 11.5)).foregroundColor(Palette.dim)
            Text(pct.map { "\($0)%" } ?? "–").font(.system(size: compact ? 14 : 21, weight: .semibold).monospacedDigit())
            if !compact {
                ZStack(alignment: .bottom) {
                    Rectangle().fill(Palette.fill).frame(height: 1)
                    Graph(points: points, closed: true).fill(Palette.accent.opacity(0.14))
                    Graph(points: points, closed: false).stroke(Palette.accent, style: StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round))
                }
                .frame(height: 24).padding(.top, 4).padding(.bottom, 3)
                Text(sub).font(.system(size: 11)).foregroundColor(Palette.dim)
            }
        }
        .lineLimit(1)
        .padding(.horizontal, 12).padding(.vertical, compact ? 8 : 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: compact ? 12 : 14))
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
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

private struct IconButton: View {
    let symbol: String
    let label: String
    var on = false
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 12, weight: .medium))
                .foregroundColor(on ? Palette.accentText : Palette.sub)
                .frame(width: 30, height: 30)
                .background(hover ? Palette.fillHover : .clear, in: RoundedRectangle(cornerRadius: 8))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help(label)
        .accessibilityLabel(label)
    }
}

private struct Filled: ButtonStyle {
    let primary: Bool
    var height: CGFloat = 36

    func makeBody(configuration: Configuration) -> some View { Surface(configuration: configuration, style: self) }

    private struct Surface: View {
        let configuration: Configuration
        let style: Filled
        @State private var hover = false

        var body: some View {
            let strong = hover || configuration.isPressed
            configuration.label
                .font(.system(size: 12.5, weight: .semibold)).lineLimit(1)
                .foregroundColor(style.primary ? .white : Palette.text)
                .padding(.horizontal, 12)
                .frame(maxWidth: .infinity).frame(height: style.height)
                .background(
                    style.primary ? (strong ? Palette.accentHover : Palette.accent) : (strong ? Palette.fillHover : Palette.fill),
                    in: RoundedRectangle(cornerRadius: 10)
                )
                .contentShape(Rectangle())
                .onHover { hover = $0 }
        }
    }
}

struct SettingsView: View {
    @ObservedObject var store: Store
    @AppStorage(Key.ollamaURL) private var ollama = ""
    @AppStorage(Key.lmStudioURL) private var lmStudio = ""
    @AppStorage(Key.lmStudioToken) private var lmToken = ""
    @AppStorage(Key.llamaCppURL) private var llama = ""
    @AppStorage(Key.vllmURL) private var vllm = ""
    @AppStorage(Key.share) private var share = false
    @AppStorage(Key.swapUnload) private var swap = true
    @AppStorage(Key.checkUpdates) private var updates = true
    @AppStorage(Key.theme) private var theme = "auto"
    @State private var devices: [Device] = Config.devices()
    @State private var newCode = ""
    @State private var codeError: String?
    @State private var copyStatus: (ok: Bool, text: String)?
    @State private var login = LoginItem.isOn
    @State private var loginError: String?

    var body: some View {
        Form {
            Section("함께 볼 장비") {
                if devices.isEmpty {
                    Text("등록된 다른 장비가 없습니다. 다른 장비에서 복사한 연결 코드를 아래에 붙여 넣으세요.")
                        .font(.caption).foregroundColor(.secondary)
                }
                ForEach(devices) { d in
                    HStack {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(d.name).font(.system(size: 13, weight: .medium))
                            Text(d.addr).font(.caption).foregroundColor(.secondary)
                        }
                        Spacer()
                        Button("삭제") { removeDevice(d) }
                    }
                }
                HStack(spacing: 8) {
                    TextField("연결 코드", text: $newCode, prompt: Text("nodypulse://…"))
                        .labelsHidden()
                        .onSubmit { addDevice() }
                    Button("추가") { addDevice() }
                        .disabled(newCode.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                if let codeError {
                    Text(codeError).foregroundColor(Palette.danger).font(.caption)
                }
            }
            Section("이 Mac 공유") {
                Toggle("다른 장비에서 이 Mac을 보고 모델을 바꿀 수 있게 허용", isOn: $share)
                    .onChange(of: share) { on in
                        copyStatus = nil
                        store.syncShare {
                            if on {
                                let res = store.copyConnectionCode()
                                copyStatus = (res.ok, res.message)
                            }
                        }
                    }
                Text("켜면 연결 코드가 복사됩니다. 그 코드를 다른 장비의 설정에 붙여 넣으세요. 같은 공유기나 Tailscale 안에서만 연결됩니다.")
                    .font(.caption).foregroundColor(.secondary)
                HStack {
                    Button("연결 코드 복사") {
                        let res = store.copyConnectionCode()
                        copyStatus = (res.ok, res.message)
                    }
                    .disabled(!store.isSharing)
                    Spacer()
                }
                if let err = store.shareError {
                    Text(err).foregroundColor(Palette.danger).font(.caption)
                } else if let copyStatus {
                    Text(copyStatus.text)
                        .foregroundColor(copyStatus.ok ? Palette.accentText : Palette.danger)
                        .font(.caption)
                }
            }
            Section("로컬 LLM 서버") {
                TextField("Ollama", text: $ollama)
                TextField("LM Studio", text: $lmStudio)
                SecureField("LM Studio 토큰", text: $lmToken)
                TextField("llama.cpp", text: $llama)
                TextField("vLLM", text: $vllm)
            }
            Section("동작") {
                Picker("화면 모드", selection: $theme) {
                    Text("macOS 설정에 맞춤").tag("auto")
                    Text("밝게").tag("light")
                    Text("어둡게").tag("dark")
                }
                Toggle("모델을 바꿀 때 기존 모델을 먼저 내리기", isOn: $swap)
                Toggle("새 버전 자동으로 받아 두기", isOn: $updates)
                Toggle("로그인할 때 함께 실행", isOn: $login)
                    .onChange(of: login) { on in
                        loginError = LoginItem.set(on)
                        if loginError != nil { login = LoginItem.isOn }
                    }
                if let loginError { Text(loginError).foregroundColor(Palette.danger).font(.caption) }
            }
            Text("바꾸면 바로 반영됩니다. 연결 코드를 아는 사람은 이 Mac의 모델을 바꿀 수 있으니 공개하지 마세요.")
                .font(.caption).foregroundColor(.secondary)
        }
        .formStyle(.grouped)
        .frame(width: 480, height: 680)
        .onAppear { devices = Config.devices() }
    }

    private func addDevice() {
        let trimmed = newCode.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        switch Device.parse(trimmed) {
        case let .success(d):
            devices.removeAll { $0.addr == d.addr }
            devices.append(d)
            Config.setDevices(devices)
            newCode = ""
            codeError = nil
            store.reloadSettings(force: true)
        case let .failure(err):
            codeError = err.localizedDescription
        }
    }

    private func removeDevice(_ d: Device) {
        devices.removeAll { $0.addr == d.addr }
        Config.setDevices(devices)
        store.reloadSettings(force: true)
    }
}

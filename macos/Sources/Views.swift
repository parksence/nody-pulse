import SwiftUI

/// Windows 위젯과 같은 색. 시스템의 밝은·어두운 모드를 따라 바뀐다.
enum Palette {
    static let bg = dynamic(0xF2F2F7, 0x1C1C1E)
    static let card = dynamic(0xFFFFFF, 0x2C2C2E)
    static let text = dynamic(0x1D1D1F, 0xF5F5F7)
    static let sub = dynamic(0x515154, 0xB4B4B9)
    static let dim = dynamic(0x6A6A6F, 0xA0A0A6)
    static let fill = dynamic(0xEDEDF1, 0x3A3A3C)
    static let fillHover = dynamic(0xE0E0E5, 0x48484A)
    static let track = dynamic(0xE4E4E9, 0x2C2C2E)
    static let thumb = dynamic(0xFFFFFF, 0x55555A)
    static let accent = dynamic(0x0071E3, 0x0071E3)
    static let accentHover = dynamic(0x0062C4, 0x0A7AEA)
    static let accentSoft = dynamic(0xE8F2FF, 0x1B3350)
    static let accentText = dynamic(0x0060C0, 0x7CBCFF)
    static let danger = dynamic(0xD70015, 0xFF7A73)
    static let good = dynamic(0x34C759, 0x30D158)
    static let wait = dynamic(0xFF9500, 0xFF9F0A)
    static let edge = dynamic(0xD9D9DE, 0x3A3A3C)

    static let cpu = dynamic(0x0A7AFF, 0x0A84FF)
    static let ram = dynamic(0x34C759, 0x30D158)
    static let gpu = dynamic(0xAF52DE, 0xBF5AF2)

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
    private var t: LangText { store.lang.text }
    private var sheetOpen: Bool { store.sheet != .none && !store.compact }

    var body: some View {
        VStack(spacing: 0) {
            header
            ZStack(alignment: .bottom) {
                VStack(spacing: 8) {
                    banner
                    if !store.remotes.isEmpty { deviceBar }
                    metrics
                    modelLine
                }
                .padding(.horizontal, 12)
                .padding(.bottom, store.compact ? 6 : 12)
                .frame(maxHeight: sheetOpen ? .infinity : nil, alignment: .top)
                if sheetOpen {
                    Color.black.opacity(0.4).onTapGesture { store.sheet = .none }
                    switch store.sheet {
                    case .models: ModelSheet(store: store).padding(.top, 8)
                    case .devices: DeviceSheet(store: store).padding(.top, 8)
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
            IconButton(symbol: "gearshape", label: t.settings, action: actions.settings)
            IconButton(
                symbol: store.compact ? "arrow.up.left.and.arrow.down.right" : "arrow.down.right.and.arrow.up.left",
                label: store.compact ? t.expand : t.compact
            ) {
                store.compact.toggle()
                store.sheet = .none
            }
            IconButton(symbol: store.pinned ? "pin.fill" : "pin", label: store.pinned ? t.unpin : t.pin, on: store.pinned) {
                store.pinned.toggle()
                actions.pin()
            }
            IconButton(symbol: "minus", label: t.hide, action: actions.hide)
        }
        .padding(.leading, 16).padding(.trailing, 10)
        .frame(height: 44)
    }

    @ViewBuilder private var banner: some View {
        switch store.update {
        case .none: EmptyView()
        case let .ready(tag): bannerRow(store.lang.updateReady(tag), t.restart)
        case let .manual(tag): bannerRow(store.lang.updateManual(tag), t.download)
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
            DeviceSelectorBar(name: node.name, online: node.online, countLabel: store.lang.devicesBarCount(nodes.count)) {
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
        case .idle: return t.noLoadedModel
        case .offline: return node.online ? t.noLlmRunning : node.error ?? t.deviceOffline
        }
    }

    /// 모델은 자주 볼 정보가 아니라서 한 줄로만 보여 주고, 누르면 목록을 연다.
    private var modelLine: some View {
        HStack(spacing: 6) {
            Button(action: openModels) {
                HStack(spacing: 9) {
                    if let notice = node.visibleNotice {
                        Circle().fill(Palette.danger).frame(width: 7, height: 7)
                        Text(notice).font(.system(size: 11.5)).foregroundColor(Palette.danger)
                            .lineLimit(store.compact ? 1 : 3).fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 0)
                    } else {
                        Circle().fill(llm.state.color).frame(width: 7, height: 7)
                        Text(title).font(.system(size: store.compact ? 11.5 : 12.5)).foregroundColor(Palette.sub).lineLimit(1)
                        Spacer(minLength: 4)
                        if llm.state == .loading {
                            Text(t.statusLoading).font(.system(size: 11.5)).foregroundColor(Palette.dim)
                        } else if !canStart {
                            Image(systemName: "chevron.right").font(.system(size: 10, weight: .semibold)).foregroundColor(Palette.dim)
                        }
                    }
                }
                .frame(maxWidth: .infinity, minHeight: store.compact ? 22 : 44, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(llm.state == .loading)
            if canStart && node.visibleNotice == nil {
                Button(t.startOllama) { store.toggleOllama() }.buttonStyle(Filled(primary: false, height: 28)).fixedSize()
            }
        }
        .padding(.leading, store.compact ? 6 : 16).padding(.trailing, canStart ? 8 : store.compact ? 4 : 14)
        .background(store.compact ? .clear : Palette.card, in: RoundedRectangle(cornerRadius: 14))
    }

    /// 이 Mac에 켜진 서버가 없어 바로 시작할 수 있는 상태
    private var canStart: Bool { llm.state == .offline && store.active == .local && !store.compact }

    private func openModels() {
        if llm.state == .offline { return actions.settings() }
        store.compact = false
        store.sheet = .models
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
            Metric(title: "CPU", color: Palette.cpu, pct: hw.cpuPct, sub: store.lang.cores(hw.cpuSub),
                   points: points { $0.cpu }, compact: store.compact)
            Metric(title: t.memory, color: Palette.ram, pct: hw.ramPct, sub: String(format: "%.1f / %.0fGB", gb(hw.ramUsedMb), gb(hw.ramTotalMb)),
                   points: points { $0.ram }, compact: store.compact)
            if !hw.gpus.isEmpty {
                let i = store.gpuIndex % hw.gpus.count
                let g = hw.gpus[i]
                Metric(title: hw.gpus.count > 1 ? "GPU \(i + 1)/\(hw.gpus.count)" : "GPU", color: Palette.gpu, pct: g.pct, sub: gpuSub(g),
                       points: points { $0.gpus.indices.contains(i) ? $0.gpus[i] : nil }, compact: store.compact)
                    .onTapGesture { store.gpuIndex = (i + 1) % hw.gpus.count }
            }
        }
    }

    private func gpuSub(_ g: GpuInfo) -> String {
        [g.tempC.map { "\($0)°C" }, g.vramUsedMb.map { String(format: "%.1fGB", gb($0)) }].compactMap { $0 }.joined(separator: " · ")
    }
}

private struct DeviceSelectorBar: View {
    let name: String
    let online: Bool
    let countLabel: String
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Circle().fill(online ? Palette.good : Palette.dim).frame(width: 7, height: 7)
                Text(name).font(.system(size: 12.5, weight: .semibold)).foregroundColor(Palette.text).lineLimit(1)
                Spacer()
                Text(countLabel).font(.system(size: 11.5)).foregroundColor(Palette.sub)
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
        let t = store.lang.text
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text(t.selectDevice).font(.system(size: 14, weight: .semibold))
                Spacer()
                Text(store.lang.devicesShortCount(nodes.count)).font(.system(size: 11.5)).foregroundColor(Palette.dim)
                IconButton(symbol: "xmark", label: t.close) { store.sheet = .none }
            }
            .padding(.leading, 20).padding(.trailing, 14).frame(height: 50)
            ScrollView {
                VStack(spacing: 2) {
                    ForEach(nodes, id: \.id) { item in
                        DeviceRow(node: item.node, lang: store.lang, selected: item.id == store.active) {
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
    let lang: Lang
    let selected: Bool
    let pick: () -> Void
    @State private var hover = false

    private var info: String {
        guard node.online else { return lang.text.disconnected }
        let usage = node.hw.gpus.first?.pct.map { "GPU \($0)%" } ?? "CPU \(node.hw.cpuPct)%"
        switch node.llm.state {
        case .loaded: return "\(node.llm.title ?? "")  ·  \(usage)"
        default: return "\(lang.statusLabel(node.llm.state))  ·  \(usage)"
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

    private var detail: String {
        let (llm, hw) = (store.node.llm, store.node.hw)
        var parts: [String] = []
        if llm.vramUsedMb > 0 {
            let used = String(format: "%.1f", gb(llm.vramUsedMb))
            parts.append(store.active == .local
                ? "\(store.lang.text.memory) \(used)GB"
                : "VRAM \(used)" + (hw.vramTotalMb.map { String(format: " / %.1fGB", gb($0)) } ?? "GB"))
        }
        if let ttl = llm.loaded.first?.ttlLabel, ttl.hasPrefix("~") { parts.append(store.lang.untilTime(ttl.dropFirst())) }
        return parts.joined(separator: "  ·  ")
    }

    var body: some View {
        let llm = store.node.llm
        let models = llm.installed
        let severalServers = Set(models.map(\.provider)).count > 1
        let t = store.lang.text
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text(t.selectModel).font(.system(size: 14, weight: .semibold))
                Spacer()
                Text(store.lang.sheetInstalledCount(models.count)).font(.system(size: 11.5)).foregroundColor(Palette.dim)
                IconButton(symbol: "xmark", label: t.close) { store.sheet = .none }
            }
            .padding(.leading, 20).padding(.trailing, 14).frame(height: 50)
            ScrollView {
                VStack(spacing: 2) {
                    if models.isEmpty {
                        Text(t.noSwitchableModels).font(.system(size: 12.5)).foregroundColor(Palette.dim).frame(height: 38)
                    }
                    ForEach(models) { m in
                        ModelRow(model: m, loaded: llm.isLoaded(m), activeLabel: t.statusLoaded, showServer: severalServers) { store.pick(m) }
                    }
                }
                .padding(.horizontal, 10)
            }
            .frame(height: CGFloat(min(max(models.count, 1), 5)) * 40)
            .padding(.bottom, llm.canUnload ? 4 : 10)
            if llm.canUnload {
                HStack {
                    Text(detail).font(.system(size: 11.5)).foregroundColor(Palette.dim).lineLimit(1)
                    Spacer()
                    Button(t.unload) {
                        store.sheet = .none
                        store.unloadAll()
                    }
                    .buttonStyle(Filled(primary: false, height: 30)).fixedSize()
                }
                .padding(.leading, 22).padding(.trailing, 14).padding(.bottom, 10)
            }
        }
        .background(Palette.card)
        .clipShape(RoundedRectangle(cornerRadius: 16))
    }
}

private struct ModelRow: View {
    let model: InstalledModel
    let loaded: Bool
    let activeLabel: String
    let showServer: Bool
    let pick: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: pick) {
            HStack(spacing: 8) {
                Text(model.name).font(.system(size: 12.5, weight: loaded ? .semibold : .regular)).lineLimit(1)
                Spacer()
                if loaded {
                    Text(activeLabel).font(.system(size: 11.5))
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
    let color: Color
    let pct: Int?
    let sub: String
    let points: [CGPoint]
    let compact: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.system(size: 11.5)).foregroundColor(Palette.dim)
            Text(pct.map { "\($0)%" } ?? "–").font(.system(size: compact ? 14 : 24, weight: .semibold).monospacedDigit())
            if !compact {
                ZStack(alignment: .bottom) {
                    Rectangle().fill(Palette.fill).frame(height: 1)
                    Graph(points: points, closed: true).fill(color.opacity(0.16))
                    Graph(points: points, closed: false).stroke(color, style: StrokeStyle(lineWidth: 1.8, lineCap: .round, lineJoin: .round))
                }
                .frame(height: 24).padding(.top, 4).padding(.bottom, 3)
                Text(sub).font(.system(size: 11)).foregroundColor(Palette.dim)
            }
        }
        .lineLimit(1)
        .padding(.horizontal, 12).padding(.vertical, compact ? 8 : 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: compact ? 12 : 16))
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

enum SettingsPage: CaseIterable {
    case models, general, devices

    var symbol: String {
        switch self {
        case .models: return "cpu"
        case .general: return "gearshape"
        case .devices: return "laptopcomputer.and.iphone"
        }
    }

    func name(_ t: LangText) -> String {
        switch self {
        case .models: return t.navModels
        case .general: return t.navGeneral
        case .devices: return t.secDevices
        }
    }
}

/// 왼쪽 메뉴와 오른쪽 상자로 나눈 설정 창. 바꾸면 바로 반영된다.
struct SettingsView: View {
    @ObservedObject var store: Store
    @State var page = SettingsPage.models
    @State var showAddresses = false
    @AppStorage(Key.ollamaURL) private var ollama = ""
    @AppStorage(Key.lmStudioURL) private var lmStudio = ""
    @AppStorage(Key.lmStudioToken) private var lmToken = ""
    @AppStorage(Key.llamaCppURL) private var llama = ""
    @AppStorage(Key.vllmURL) private var vllm = ""
    @AppStorage(Key.share) private var share = false
    @AppStorage(Key.swapUnload) private var swap = true
    @AppStorage(Key.checkUpdates) private var updates = true
    @AppStorage(Key.theme) private var theme = "auto"
    @AppStorage(Key.language) private var language = "auto"
    @State private var devices: [Device] = Config.devices()
    @State private var newCode = ""
    @State private var codeError: String?
    @State private var copyStatus: (ok: Bool, text: String)?
    @State private var login = LoginItem.isOn
    @State private var loginError: String?
    @State private var updateStatus: String?

    private var t: LangText { store.lang.text }

    var body: some View {
        HStack(spacing: 0) {
            VStack(spacing: 4) {
                ForEach(SettingsPage.allCases, id: \.self) { navRow($0) }
                Spacer()
            }
            .padding(12).frame(width: 184)
            .background(Palette.track)
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 6) {
                    if showAddresses {
                        IconButton(symbol: "chevron.left", label: t.navModels, on: true) { showAddresses = false }
                    }
                    Text(showAddresses ? t.addresses : page.name(t)).font(.system(size: 22, weight: .bold))
                }
                .frame(height: 30)
                switch page {
                case .models: if showAddresses { addresses } else { models }
                case .general: general
                case .devices: devicesPage
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 24).padding(.vertical, 18)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .font(.system(size: 13))
        .foregroundColor(Palette.text)
        .toggleStyle(.switch)
        .tint(Palette.good)
        .frame(width: 720, height: 560)
        .background(Palette.bg)
        .onAppear { devices = Config.devices() }
    }

    private func navRow(_ p: SettingsPage) -> some View {
        let on = page == p
        return Button {
            page = p
            showAddresses = false
        } label: {
            HStack(spacing: 9) {
                Image(systemName: p.symbol).font(.system(size: 13)).frame(width: 20)
                Text(p.name(t)).fontWeight(on ? .semibold : .regular).lineLimit(1)
                Spacer(minLength: 0)
            }
            .foregroundColor(on ? .white : Palette.text)
            .padding(.horizontal, 8).frame(height: 34)
            .background(on ? Palette.accent : .clear, in: RoundedRectangle(cornerRadius: 8))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func card<C: View>(@ViewBuilder _ content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 0, content: content)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Palette.card, in: RoundedRectangle(cornerRadius: 12))
    }

    private var line: some View { Palette.fill.frame(height: 1).padding(.leading, 16) }

    private func row<C: View>(_ title: String, _ desc: String? = nil, @ViewBuilder _ control: () -> C) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                if let desc { caption(desc) }
            }
            Spacer(minLength: 8)
            control()
        }
        .padding(.horizontal, 16).padding(.vertical, 11).frame(minHeight: 48)
    }

    private func caption(_ text: String, _ color: Color = Palette.dim) -> some View {
        Text(text).font(.system(size: 11.5)).foregroundColor(color).fixedSize(horizontal: false, vertical: true)
    }

    private func toggle(_ title: String, _ desc: String? = nil, _ on: Binding<Bool>) -> some View {
        row(title, desc) { Toggle(title, isOn: on).labelsHidden() }
    }

    // MARK: 모델

    private func isOnline(_ p: Provider) -> Bool { store.local.llm.servers.components(separatedBy: " · ").contains(p.label) }

    @ViewBuilder private var models: some View {
        let ready = Provider.allCases.contains(where: isOnline)
        card {
            HStack(alignment: .top, spacing: 14) {
                Image(systemName: ready ? "checkmark" : "cpu")
                    .font(.system(size: 14, weight: .bold)).foregroundColor(.white)
                    .frame(width: 32, height: 32).background(ready ? Palette.good : Palette.dim, in: Circle())
                VStack(alignment: .leading, spacing: 5) {
                    Text(ready ? t.readyTitle : t.noneTitle).font(.system(size: 14, weight: .semibold))
                    caption(ready ? t.readyBody : t.noneBody, Palette.sub)
                    if !ready {
                        HStack(spacing: 8) {
                            Button(t.startOllama) { store.toggleOllama() }.buttonStyle(Filled(primary: true, height: 30))
                            Button(t.getOllama) { NSWorkspace.shared.open(URL(string: "https://ollama.com/download")!) }
                                .buttonStyle(Filled(primary: false, height: 30))
                        }
                        .fixedSize().padding(.top, 5)
                    }
                }
            }
            .padding(16)
        }
        card {
            // 널리 쓰는 두 서버는 늘 보여 주고, 나머지는 켜져 있을 때만 보여 준다.
            let shown = Provider.allCases.filter { $0 == .ollama || $0 == .lmStudio || isOnline($0) }
            ForEach(shown, id: \.self) { p in
                if p != shown.first { line }
                row(p.label) {
                    let on = isOnline(p)
                    let count = store.local.llm.installed.filter { $0.provider == p }.count
                    Text(!on ? t.notRunning : count == 0 ? t.connected : "\(t.connected)  ·  \(store.lang.installedCount(count))")
                        .foregroundColor(Palette.dim)
                    Circle().fill(on ? Palette.good : Palette.dim).frame(width: 8, height: 8)
                }
            }
        }
        card {
            toggle(t.chkSwap, t.swapDesc, $swap)
            line
            Button { showAddresses = true } label: {
                row(t.addresses) {
                    Image(systemName: "chevron.right").font(.system(size: 11, weight: .semibold)).foregroundColor(Palette.dim)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
    }

    @ViewBuilder private var addresses: some View {
        caption(t.addressesDesc)
        card {
            addressRow("Ollama", $ollama)
            line
            addressRow("LM Studio", $lmStudio)
            line
            addressRow("llama.cpp", $llama)
            line
            addressRow("vLLM", $vllm)
            line
            row(t.lmToken) { SecureField(t.lmToken, text: $lmToken).labelsHidden().textFieldStyle(.roundedBorder).frame(width: 270) }
        }
    }

    private func addressRow(_ name: String, _ text: Binding<String>) -> some View {
        row(name) { TextField(name, text: text).labelsHidden().textFieldStyle(.roundedBorder).frame(width: 270) }
    }

    // MARK: 일반

    @ViewBuilder private var general: some View {
        card {
            row(t.themeLabel) {
                Picker(t.themeLabel, selection: $theme) {
                    Text(t.auto).tag("auto")
                    Text(t.themeLight).tag("light")
                    Text(t.themeDark).tag("dark")
                }
                .pickerStyle(.segmented).labelsHidden().fixedSize()
            }
            line
            row(t.languageLabel) {
                Picker(t.languageLabel, selection: $language) {
                    Text(t.langAuto).tag("auto")
                    ForEach(Lang.allCases, id: \.rawValue) { l in Text(l.nativeName).tag(l.rawValue) }
                }
                .labelsHidden().fixedSize()
                .onChange(of: language) { _ in store.syncLanguage() }
            }
        }
        card {
            toggle(t.autostartMac, nil, $login)
                .onChange(of: login) { on in
                    loginError = LoginItem.set(on)
                    if loginError != nil { login = LoginItem.isOn }
                }
            if let loginError { caption(loginError, Palette.danger).padding([.horizontal, .bottom], 16) }
            line
            toggle(t.chkUpdates, t.updatesDesc, $updates)
        }
        card {
            row("\(t.version)  \(appVersion)", updateStatus) {
                Button(t.checkUpdates) { Task { updateStatus = await store.checkUpdate() } }
                    .buttonStyle(Filled(primary: false, height: 30)).fixedSize()
            }
        }
    }

    // MARK: 다른 장비

    @ViewBuilder private var devicesPage: some View {
        caption(t.devicesOptional)
        ScrollView {
            VStack(spacing: 14) {
                card {
                    toggle(t.shareTitle, t.shareDesc, $share)
                        .onChange(of: share) { on in
                            copyStatus = nil
                            store.syncShare { if on { copyCode() } }
                        }
                    if store.isSharing {
                        Button(t.copyCodeBtn, action: copyCode).buttonStyle(Filled(primary: false, height: 30)).fixedSize()
                            .padding([.horizontal, .bottom], 16)
                    }
                    if let err = store.shareError {
                        caption(err, Palette.danger).padding([.horizontal, .bottom], 16)
                    } else if let copyStatus {
                        caption(copyStatus.text, copyStatus.ok ? Palette.sub : Palette.danger).padding([.horizontal, .bottom], 16)
                    }
                }
                card {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(t.addTitle)
                        caption(t.addDesc)
                    }
                    .padding(.horizontal, 16).padding(.top, 12)
                    HStack(spacing: 8) {
                        TextField(t.codeLabel, text: $newCode, prompt: Text("nodypulse://…"))
                            .labelsHidden().textFieldStyle(.roundedBorder).onSubmit { addDevice() }
                        Button(t.add) { addDevice() }.buttonStyle(Filled(primary: true, height: 30)).fixedSize()
                    }
                    .padding(.horizontal, 16).padding(.vertical, 12)
                    if let codeError { caption(codeError, Palette.danger).padding([.horizontal, .bottom], 16) }
                    ForEach(devices) { d in
                        line
                        row(d.name, d.addr) {
                            Button(t.remove) { removeDevice(d) }.buttonStyle(Filled(primary: false, height: 28)).fixedSize()
                        }
                    }
                }
            }
        }
    }

    private func copyCode() {
        let res = store.copyConnectionCode()
        copyStatus = (res.ok, res.message)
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
        case .failure:
            codeError = t.errBadCode
        }
    }

    private func removeDevice(_ d: Device) {
        devices.removeAll { $0.addr == d.addr }
        Config.setDevices(devices)
        store.reloadSettings(force: true)
    }
}

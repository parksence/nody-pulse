import SwiftUI

/// Windows 위젯(draw.rs)과 같은 색. 시스템의 밝은·어두운 모드를 따라 바뀐다.
enum Palette {
    static let bg = dynamic(0xF4F5F7, 0x131417)
    static let card = dynamic(0xFFFFFF, 0x1E2025)
    static let cardEdge = dynamic(0xE5E8EC, 0x2C2F37)
    static let track = dynamic(0xEBEEF2, 0x181A1F)
    static let divider = dynamic(0xE6E9EE, 0x292C34)
    static let text = dynamic(0x191F28, 0xF4F5F7)
    static let sub = dynamic(0x4E5968, 0xB0B8C4)
    static let dim = dynamic(0x5E6876, 0x939CA9)
    static let fill = dynamic(0xF0F2F5, 0x2A2D35)
    static let fillHover = dynamic(0xE3E7ED, 0x363A45)
    static let thumb = dynamic(0xFFFFFF, 0x3A3E4A)
    static let accent = dynamic(0x0064FF, 0x0066F5)
    static let accentHover = dynamic(0x0052CC, 0x1A6CF0)
    static let accentSoft = dynamic(0xEBF3FF, 0x172B4D)
    static let accentText = dynamic(0x0052CC, 0x7AB8FF)
    static let good = dynamic(0x22B55A, 0x30D158)
    static let wait = dynamic(0xF59E0B, 0xFF9F0A)
    static let danger = dynamic(0xD32929, 0xFF6B6B)
    static let edge = dynamic(0xD5DAE1, 0x343842)

    static let cpu = dynamic(0x007AFF, 0x3B9AFF)
    static let ram = dynamic(0x22B55A, 0x30D158)
    static let gpu = dynamic(0x8B5CF6, 0xB57BFF)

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

/// 화면 전체가 함께 쓰는 글자 크기. Windows의 `Fonts`(draw.rs)와 같다.
enum Type {
    static let heading = Font.system(size: 20, weight: .bold)
    static let value = Font.system(size: 27, weight: .bold).monospacedDigit()
    static let compactValue = Font.system(size: 16, weight: .bold).monospacedDigit()
    static let title = Font.system(size: 14, weight: .semibold)
    static let body = Font.system(size: 13)
    static let strong = Font.system(size: 13, weight: .semibold)
    static let small = Font.system(size: 11.5).monospacedDigit()
    static let notice = Font.system(size: 12)
}

/// 위젯 크기. Windows의 renderer.rs와 같다.
enum Metrics {
    static let width: CGFloat = 368
    static let compactWidth: CGFloat = 296
    static let pad: CGFloat = 14
    static let gap: CGFloat = 10
    static let header: CGFloat = 46
    static let metric: CGFloat = 124
    static let model: CGFloat = 46
    static let compactMetric: CGFloat = 58
    static let compactModel: CGFloat = 38
    static let compactFoot: CGFloat = 4
    static let sheetHead: CGFloat = 52
    static let sheetPad: CGFloat = 6
    static let sheetFoot: CGFloat = 48
    static let row: CGFloat = 42
    static let sheetRows = 5

    static func rows(_ count: Int) -> CGFloat { CGFloat(min(max(count, 1), sheetRows)) * row }
}

private extension View {
    /// 1px 테두리를 두른 상자
    func cardSurface(_ radius: CGFloat, _ fill: Color = Palette.card) -> some View {
        background(fill, in: RoundedRectangle(cornerRadius: radius))
            .overlay(RoundedRectangle(cornerRadius: radius).strokeBorder(Palette.cardEdge))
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

    @State private var hoverModel = false

    private var node: NodeState { store.node }
    private var llm: LlmSnapshot { node.llm }
    private var t: LangText { store.lang.text }
    private var sheetOpen: Bool { store.sheet != .none && !store.compact }

    var body: some View {
        VStack(spacing: 0) {
            header
            ZStack(alignment: .bottom) {
                VStack(spacing: Metrics.gap) {
                    banner
                    if !store.remotes.isEmpty { deviceBar }
                    metrics
                    modelLine.padding(.top, store.compact ? -Metrics.gap : 0)
                }
                .padding(.horizontal, Metrics.pad)
                .padding(.bottom, store.compact ? Metrics.compactFoot : Metrics.pad)
                .frame(maxHeight: sheetOpen ? .infinity : nil, alignment: .top)
                if sheetOpen {
                    Color.black.opacity(0.4).onTapGesture { store.sheet = .none }
                    switch store.sheet {
                    case .models: ModelSheet(store: store).padding(.top, Metrics.gap)
                    case .devices: DeviceSheet(store: store).padding(.top, Metrics.gap)
                    case .none: EmptyView()
                    }
                }
            }
        }
        .foregroundColor(Palette.text)
        .frame(width: store.compact ? Metrics.compactWidth : Metrics.width)
        .fixedSize(horizontal: false, vertical: true)
        .background(Palette.bg)
        .clipShape(RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Palette.edge))
    }

    private var header: some View {
        HStack(spacing: 4) {
            Text("Nody Pulse").font(Type.title)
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
        .padding(.leading, Metrics.pad + 2).padding(.trailing, 10)
        .frame(height: Metrics.header)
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
            Text(text).font(Type.strong).foregroundColor(Palette.accentText).lineLimit(1)
            Spacer()
            Button(button, action: actions.update).buttonStyle(Filled(primary: true, height: 30)).fixedSize()
        }
        .padding(.leading, 13).padding(.trailing, 7).frame(height: 44)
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
                Text(name).font(Type.strong).lineLimit(1)
                if let online { Circle().fill(online ? Palette.good : Palette.dim).frame(width: 6, height: 6) }
            }
            .foregroundColor(on ? Palette.text : Palette.sub)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(on ? Palette.thumb : .clear, in: RoundedRectangle(cornerRadius: 9))
            .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(on ? Palette.cardEdge : .clear))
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
        let active = llm.state == .loaded || llm.state == .loading
        return HStack(spacing: 6) {
            Button(action: openModels) {
                HStack(spacing: 10) {
                    if let notice = node.visibleNotice {
                        Circle().fill(Palette.danger).frame(width: 8, height: 8)
                        Text(notice).font(Type.notice).lineSpacing(2).foregroundColor(Palette.danger)
                            .lineLimit(store.compact ? 1 : 3).fixedSize(horizontal: false, vertical: true)
                            .padding(.vertical, store.compact ? 0 : 7)
                        Spacer(minLength: 0)
                    } else {
                        Circle().fill(llm.state.color).frame(width: 8, height: 8)
                        Text(title).font(store.compact ? Type.small : Type.body).foregroundColor(active ? Palette.text : Palette.sub).lineLimit(1)
                        Spacer(minLength: 4)
                        if llm.state == .loading {
                            Text(t.statusLoading).font(Type.small).foregroundColor(Palette.sub)
                        } else if !canStart {
                            Image(systemName: "chevron.right").font(.system(size: 11, weight: .semibold)).foregroundColor(Palette.sub)
                        }
                    }
                }
                .frame(maxWidth: .infinity, minHeight: store.compact ? Metrics.compactModel : Metrics.model, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(llm.state == .loading)
            if canStart && node.visibleNotice == nil {
                Button(t.startOllama) { store.toggleOllama() }.buttonStyle(Filled(primary: false, height: 30)).fixedSize()
            }
        }
        .padding(.leading, store.compact ? 4 : 16).padding(.trailing, canStart ? 8 : store.compact ? 4 : 14)
        .background {
            if !store.compact {
                Color.clear.cardSurface(14, hoverModel && node.visibleNotice == nil ? Palette.fillHover : Palette.card)
            }
        }
        .onHover { hoverModel = $0 }
    }

    /// 이 Mac에 켜진 서버가 없어 바로 시작할 수 있는 상태
    private var canStart: Bool { llm.state == .offline && store.active == .local && !store.compact }

    private func openModels() {
        if llm.state == .offline { return actions.settings() }
        store.compact = false
        store.sheet = .models
        // 설치 목록은 1분 동안 다시 묻지 않으므로, 펼칠 때 새로 받은 모델까지 확인한다.
        if store.active == .local { Task { await store.refreshLlm(force: true) } }
    }

    private var metrics: some View {
        let hw = node.hw
        let points = { (f: @escaping (Sample) -> Int?) -> [CGPoint] in
            guard let last = node.history.last?.at else { return [] }
            return node.history.compactMap { s in
                f(s).map { CGPoint(x: 1 - last.timeIntervalSince(s.at) / NodeState.historySeconds, y: Double(min($0, 100)) / 100) }
            }
        }
        return HStack(spacing: Metrics.gap) {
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
                Circle().fill(online ? Palette.good : Palette.dim).frame(width: 8, height: 8)
                Text(name).font(Type.strong).foregroundColor(Palette.text).lineLimit(1)
                Spacer()
                Text(countLabel).font(Type.small).foregroundColor(Palette.sub)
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
                Text(t.selectDevice).font(Type.title)
                Spacer()
                Text(store.lang.devicesShortCount(nodes.count)).font(Type.small).foregroundColor(Palette.dim)
                IconButton(symbol: "xmark", label: t.close) { store.sheet = .none }
            }
            .padding(.leading, 20).padding(.trailing, Metrics.pad).frame(height: Metrics.sheetHead)
            Palette.divider.frame(height: 1)
            ScrollView {
                VStack(spacing: 0) {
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
            .frame(height: Metrics.rows(nodes.count))
            .padding(.vertical, Metrics.sheetPad)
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
                Circle().fill(node.online ? node.llm.state.color : Palette.dim).frame(width: 8, height: 8)
                Text(node.name).font(selected ? Type.strong : Type.body).lineLimit(1)
                Spacer()
                Text(info).font(Type.small).foregroundColor(selected ? Palette.accentText : Palette.dim).lineLimit(1)
                if selected {
                    Image(systemName: "checkmark").font(.system(size: 11, weight: .semibold))
                }
            }
            .foregroundColor(selected ? Palette.accentText : Palette.text)
            .padding(.horizontal, 11).frame(height: Metrics.row - 2)
            .background(selected ? Palette.accentSoft : hover ? Palette.fill : .clear, in: RoundedRectangle(cornerRadius: 10))
            .padding(.vertical, 1)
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
                Text(t.selectModel).font(Type.title)
                Spacer()
                Text(store.lang.sheetInstalledCount(models.count)).font(Type.small).foregroundColor(Palette.dim)
                IconButton(symbol: "xmark", label: t.close) { store.sheet = .none }
            }
            .padding(.leading, 20).padding(.trailing, Metrics.pad).frame(height: Metrics.sheetHead)
            Palette.divider.frame(height: 1)
            ScrollView {
                VStack(spacing: 0) {
                    if models.isEmpty {
                        Text(t.noSwitchableModels).font(Type.body).foregroundColor(Palette.dim).frame(height: Metrics.row)
                    }
                    ForEach(models) { m in
                        ModelRow(model: m, loaded: llm.isLoaded(m), activeLabel: t.statusLoaded, showServer: severalServers) { store.pick(m) }
                    }
                }
                .padding(.horizontal, 10)
            }
            .frame(height: Metrics.rows(models.count))
            .padding(.vertical, Metrics.sheetPad)
            if llm.canUnload {
                Palette.divider.frame(height: 1)
                HStack {
                    Text(detail).font(Type.small).foregroundColor(Palette.dim).lineLimit(1)
                    Spacer()
                    Button(t.unload) {
                        store.sheet = .none
                        store.unloadAll()
                    }
                    .buttonStyle(Filled(primary: false, height: 30)).fixedSize()
                }
                .padding(.leading, 20).padding(.trailing, Metrics.pad).frame(height: Metrics.sheetFoot)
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
                Text(model.name).font(loaded ? Type.strong : Type.body).lineLimit(1)
                Spacer()
                if loaded {
                    Text(activeLabel).font(Type.small)
                    Image(systemName: "checkmark").font(.system(size: 11, weight: .semibold))
                } else {
                    Text(showServer ? "\(model.provider.label)  ·  \(model.sizeText)" : model.sizeText)
                        .font(Type.small).foregroundColor(Palette.dim).lineLimit(1).fixedSize()
                }
            }
            .foregroundColor(loaded ? Palette.accentText : Palette.text)
            .padding(.horizontal, 11).frame(height: Metrics.row - 2)
            .background(loaded ? Palette.accentSoft : hover ? Palette.fill : .clear, in: RoundedRectangle(cornerRadius: 10))
            .padding(.vertical, 1)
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
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(Type.small).foregroundColor(Palette.dim).frame(height: 16)
            Text(pct.map { "\($0)%" } ?? "–")
                .font(compact ? Type.compactValue : Type.value)
                .foregroundColor(pct == nil ? Palette.dim : Palette.text)
                .frame(height: compact ? 22 : 34)
                .padding(.top, compact ? 2 : 1)
            if !compact {
                ZStack(alignment: .bottom) {
                    Rectangle().fill(Palette.divider).frame(height: 1)
                    if points.count > 1 {
                        Graph(points: points, closed: true).fill(color.opacity(scheme == .dark ? 0.22 : 0.18))
                        Graph(points: points, closed: false).stroke(color, style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                    }
                    // 기록이 한두 개뿐이어도 지금 값이 어디인지 보이게 한다.
                    NowDot(point: points.last, radius: 5).fill(color.opacity(0.22))
                    NowDot(point: points.last, radius: 2.5).fill(color)
                }
                .frame(height: 26).padding(.top, 6).padding(.trailing, 2)
                Text(sub).font(Type.small).foregroundColor(Palette.dim).frame(height: 16).padding(.top, 4)
            }
            Spacer(minLength: 0)
        }
        .lineLimit(1)
        .padding(.horizontal, compact ? 11 : 13).padding(.top, compact ? 9 : 11)
        .frame(maxWidth: .infinity, alignment: .leading)
        .frame(height: compact ? Metrics.compactMetric : Metrics.metric)
        .cardSurface(compact ? 12 : 16)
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

/// 그래프 끝에서 지금 값을 가리키는 점
private struct NowDot: Shape {
    let point: CGPoint?
    let radius: CGFloat

    func path(in r: CGRect) -> Path {
        guard let point else { return Path() }
        let at = CGPoint(x: r.minX + r.width * point.x, y: r.maxY - r.height * point.y)
        return Path(ellipseIn: CGRect(x: at.x - radius, y: at.y - radius, width: radius * 2, height: radius * 2))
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
                .frame(width: 28, height: 28)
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
                .font(Type.strong).lineLimit(1)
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

/// 테두리가 또렷한 입력칸. 고르면 테두리가 강조색으로 바뀐다.
private struct InputBox<Field: View>: View {
    @ViewBuilder let field: Field
    @FocusState private var focused: Bool

    var body: some View {
        field
            .labelsHidden().textFieldStyle(.plain).font(Type.body).focused($focused)
            .padding(.horizontal, 10).frame(height: 30)
            .background(Palette.fill, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(focused ? Palette.accentText : Palette.cardEdge, lineWidth: focused ? 2 : 1))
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
    @State var copyStatus: (ok: Bool, text: String)?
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
            .padding(.horizontal, 10).padding(.vertical, 16).frame(width: 176)
            .background(Palette.track)
            .overlay(alignment: .trailing) { Palette.divider.frame(width: 1) }
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 6) {
                    if showAddresses {
                        IconButton(symbol: "chevron.left", label: t.navModels, on: true) { showAddresses = false }
                    }
                    Text(showAddresses ? t.addresses : page.name(t)).font(Type.heading)
                }
                .frame(height: 28)
                switch page {
                case .models: if showAddresses { addresses } else { models }
                case .general: general
                case .devices: devicesPage
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 24).padding(.top, 20).padding(.bottom, 16)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .font(Type.body)
        .foregroundColor(Palette.text)
        .toggleStyle(.switch)
        .tint(Palette.good)
        .frame(width: 680, height: 484)
        .background(Palette.bg)
        .onAppear { devices = Config.devices() }
        .onChange(of: store.lang) { _ in
            // 이미 띄운 안내와 오류는 예전 언어로 적혀 있다.
            (copyStatus, codeError, updateStatus) = (nil, nil, nil)
        }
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
            .foregroundColor(on ? Palette.accentText : Palette.text)
            .padding(.horizontal, 10).frame(height: 36)
            .background(on ? Palette.accentSoft : .clear, in: RoundedRectangle(cornerRadius: 10))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func card<C: View>(@ViewBuilder _ content: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 0, content: content)
            .frame(maxWidth: .infinity, alignment: .leading)
            .cardSurface(14)
    }

    private var line: some View { Palette.divider.frame(height: 1).padding(.horizontal, 16) }

    private func row<C: View>(_ title: String, _ desc: String? = nil, @ViewBuilder _ control: () -> C) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                if let desc { caption(desc) }
            }
            Spacer(minLength: 8)
            control()
        }
        .padding(.horizontal, 16).padding(.vertical, 10).frame(minHeight: 50)
    }

    private func caption(_ text: String, _ color: Color = Palette.dim) -> some View {
        Text(text).font(Type.notice).lineSpacing(3).foregroundColor(color).fixedSize(horizontal: false, vertical: true)
    }

    /// 방금 한 일의 결과를 담는 옅은 색 상자
    private func callout(_ title: String, _ text: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(Type.strong).foregroundColor(Palette.accentText)
            caption(text, Palette.text)
        }
        .padding(12).frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.accentSoft, in: RoundedRectangle(cornerRadius: 10))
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
                    Text(ready ? t.readyTitle : t.noneTitle).font(Type.title)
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
            row(t.lmToken) { InputBox { SecureField(t.lmToken, text: $lmToken) }.frame(width: 260) }
        }
    }

    private func addressRow(_ name: String, _ text: Binding<String>) -> some View {
        row(name) { InputBox { TextField(name, text: text) }.frame(width: 260) }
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
        // 이미 쓰고 있는 사람에게는 선택 사항이라는 안내가 필요 없다.
        if devices.isEmpty && !share { caption(t.devicesOptional) }
        ScrollView {
            VStack(spacing: 12) {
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
                    } else if share, store.isSharing, let copyStatus {
                        callout(copyStatus.ok ? t.codeCopiedTitle : t.codeTitle, copyStatus.text).padding([.horizontal, .bottom], 16)
                    }
                }
                card {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(t.addTitle)
                        caption(t.addDesc)
                    }
                    .padding(.horizontal, 16).padding(.top, 12)
                    HStack(spacing: 8) {
                        InputBox { TextField(t.codeLabel, text: $newCode, prompt: Text("nodypulse://…")).onSubmit { addDevice() } }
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
            .padding(.bottom, 28)
        }
        .padding(.bottom, -28)  // 넘치는 목록은 창 끝까지 이어져 보이게 한다.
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

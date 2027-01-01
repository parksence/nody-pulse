import AppKit
import Metal
import SwiftUI

enum ActiveNode: Equatable, Hashable {
    case local
    /// 연결 주소(`호스트:포트`). 목록 순서가 바뀌어도 같은 장비를 가리킨다.
    case remote(String)
}

enum SheetKind: Equatable {
    case none
    case models
    case devices
}

struct RemoteEntry: Identifiable {
    var device: Device
    var node: NodeState
    var id: String { device.addr }
}

@MainActor
final class Store: ObservableObject {
    @Published var local = NodeState(name: "이 Mac")
    @Published var remotes: [RemoteEntry] = []
    @Published var active = ActiveNode.local
    @Published var compact = false
    @Published var pinned = true
    @Published var sheet = SheetKind.none
    @Published var gpuIndex = 0
    @Published var update = UpdateState.none
    @Published var isSharing = false
    @Published var shareError: String?
    @Published var lang = Lang.resolve(Config.text(Key.language))

    /// 위젯을 숨긴 동안에는 화면 상태를 건드리지 않고, 다시 보일 때 밀린 기록을 한꺼번에 넣는다.
    var isVisible = true {
        didSet { if isVisible { flushHiddenSamples() } }
    }
    private var hiddenSamples: [(hw: HwSnapshot, at: Date)] = []
    /// 메뉴 막대에 보이는 값
    var latestHw: HwSnapshot { hiddenSamples.last?.hw ?? local.hw }
    private var announced: (cpu: Int, llm: LlmState)?
    /// 등록한 장비가 있는 동안에만 돈다.
    private(set) var remoteTask: Task<Void, Never>?
    var onChange: () -> Void = {}
    /// 메모리가 모자랄 것 같을 때 사용자에게 묻는다. 테스트에서는 바꿔 끼운다.
    lazy var confirm: (InstalledModel, (need: UInt64, free: UInt64)) -> Bool = { [weak self] m, s in
        Store.askUser(m, s, lang: self?.lang ?? .en)
    }

    let updater = Updater(current: Bundle.main.bundleURL, version: appVersion, base: Config.text(Key.updateBase))
    private let client = LlmClient()
    private let telemetry = Telemetry()
    private let shareServer = ShareServer()
    private let shareQueue = DispatchQueue(label: "com.nodytech.pulse.share")
    private var lastSettingsKey = ""
    /// Apple Silicon에서 GPU가 무리 없이 쓸 수 있는 메모리
    private let gpuBudgetMb = MTLCreateSystemDefaultDevice().map { $0.recommendedMaxWorkingSetSize / 1_048_576 }

    var allNodes: [(id: ActiveNode, node: NodeState)] {
        [(ActiveNode.local, local)] + remotes.map { (ActiveNode.remote($0.device.addr), $0.node) }
    }

    var node: NodeState {
        switch active {
        case .local: return local
        case let .remote(addr): return remotes.first { $0.device.addr == addr }?.node ?? local
        }
    }

    func start() {
        Config.migrateIfNeeded()
        syncLanguage()
        syncDevices()
        syncShare()
        lastSettingsKey = settingsSignature()
        _ = telemetry.sample()
        Task { [weak self] in
            while let self {
                self.sampleHardware()
                try? await Task.sleep(for: .seconds(self.isVisible ? 2 : 5))
            }
        }
        Task { [weak self] in
            var force = true
            while let self {
                await self.refreshLlm(force: force)
                force = false
                try? await Task.sleep(for: .seconds(self.isVisible ? 3 : 9))
            }
        }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(20))
            while let self {
                if Config.flag(Key.checkUpdates) { _ = await self.checkUpdate() }
                try? await Task.sleep(for: .seconds(6 * 3600))
            }
        }
    }

    private func syncRemoteTask() {
        guard !remotes.isEmpty else {
            remoteTask?.cancel()
            remoteTask = nil
            return
        }
        guard remoteTask == nil else { return }
        remoteTask = Task { [weak self] in
            var force = true
            while !Task.isCancelled, let self {
                await self.refreshRemotes(force: force)
                force = false
                try? await Task.sleep(for: .seconds(self.isVisible ? 3 : 9))
            }
        }
    }

    private func settingsSignature() -> String {
        [
            Config.url(Key.ollamaURL),
            Config.url(Key.lmStudioURL),
            Config.text(Key.lmStudioToken),
            Config.url(Key.llamaCppURL),
            Config.url(Key.vllmURL),
            Config.devices().map(\.code).joined(separator: "\n"),
            String(Config.flag(Key.share)),
            String(Config.int(Key.sharePort, default: ShareNet.defaultPort)),
            Config.text(Key.agentBinary),
            Config.text(Key.language),
        ].joined(separator: "|")
    }

    func syncLanguage() {
        let next = Lang.resolve(Config.text(Key.language))
        if lang != next { lang = next }
        if local.name != next.text.thisMac { local.name = next.text.thisMac }
    }

    func reloadSettings(force: Bool = false) {
        let sig = settingsSignature()
        guard force || sig != lastSettingsKey else { return }
        lastSettingsKey = sig
        syncLanguage()
        syncDevices()
        syncShare()
        Task {
            await refreshLlm(force: true)
            await refreshRemotes(force: true)
        }
    }

    /// 이미 보고 있던 장비는 그래프 기록을 이어 쓴다.
    @discardableResult
    func syncDevices() -> Bool {
        let desired = Config.devices()
        let oldByAddr = Dictionary(uniqueKeysWithValues: remotes.map { ($0.device.addr, $0) })
        let changed = remotes.map(\.device) != desired
        var next: [RemoteEntry] = []
        for d in desired {
            if var prev = oldByAddr[d.addr] {
                prev.device = d
                prev.node.name = d.name
                next.append(prev)
            } else {
                var state = NodeState(name: d.name)
                state.online = false
                next.append(RemoteEntry(device: d, node: state))
            }
        }
        if changed { remotes = next }
        syncRemoteTask()
        if case let .remote(addr) = active, !next.contains(where: { $0.device.addr == addr }) {
            active = .local
            sheet = .none
        }
        return changed
    }

    func syncShare(onReady: (() -> Void)? = nil) {
        let enabled = Config.flag(Key.share)
        var opts: ShareOptions?
        if enabled {
            guard let token = Config.ensureShareToken() else {
                shareError = "토큰을 만들지 못했습니다."
                isSharing = false
                return
            }
            opts = ShareOptions(
                name: ShareNet.computerName(),
                token: token,
                port: Config.int(Key.sharePort, default: ShareNet.defaultPort),
                ollama: Config.url(Key.ollamaURL),
                lmStudio: Config.url(Key.lmStudioURL),
                lmStudioToken: Config.text(Key.lmStudioToken),
                llamaCpp: Config.url(Key.llamaCppURL),
                vllm: Config.url(Key.vllmURL),
                binary: Config.text(Key.agentBinary)
            )
        }
        shareQueue.async { [weak self, shareServer] in
            let err = shareServer.sync(opts)
            let running = shareServer.isRunning
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.shareError = err
                self.isSharing = running
                self.onChange()
                if err == nil && running { onReady?() }
            }
        }
    }

    func stopShare() {
        shareServer.stop()
        isSharing = false
    }

    func connectionCode() -> (code: String, reach: Reach)? {
        guard let opts = shareServer.activeOptions else { return nil }
        return ShareNet.connectionCode(name: opts.name, token: opts.token, port: opts.port)
    }

    /// 연결 코드를 클립보드에 복사하고 안내 문구를 돌려준다.
    func copyConnectionCode() -> (ok: Bool, message: String) {
        let t = lang.text
        guard isSharing else {
            return (false, shareError ?? t.shareNotOn)
        }
        guard let (code, reach) = connectionCode() else {
            return (false, t.noNetworkAddr)
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(code, forType: .string)
        let hint = reach == .tailscale ? t.copiedTailscaleShort : t.copiedLanShort
        return (true, hint)
    }

    private func sampleHardware() {
        let hw = telemetry.sample()
        if isVisible {
            local.record(hw)
        } else {
            hiddenSamples.append((hw, Date()))
            hiddenSamples.removeAll { Date().timeIntervalSince($0.at) > NodeState.historySeconds }
        }
        // 메뉴 막대에는 CPU와 LLM 상태만 나오므로 둘 다 그대로면 알리지 않는다.
        if announced?.cpu != hw.cpuPct || announced?.llm != local.llm.state {
            announced = (hw.cpuPct, local.llm.state)
            onChange()
        }
    }

    private func flushHiddenSamples() {
        guard !hiddenSamples.isEmpty else { return }
        var next = local
        for s in hiddenSamples { next.record(s.hw, at: s.at) }
        hiddenSamples = []
        local = next
    }

    /// 직접 눌러 확인했을 때 보여 줄 결과를 돌려준다.
    func checkUpdate() async -> String {
        do {
            update = try await updater.check()
        } catch {
            return error.localizedDescription
        }
        switch update {
        case .none: return lang.updateUpToDate(appVersion)
        case let .ready(tag): return lang.updateReadyMsg(tag)
        case let .manual(tag): return lang.updateManualMsg(tag)
        }
    }

    func refreshLlm(force: Bool) async {
        let localLlm = await client.poll(force: force)
        var next = local
        next.setLlm(localLlm)
        guard next.llm != local.llm else { return }
        local = next
        onChange()
    }

    /// 등록한 장비들을 동시에 조회한다. 꺼진 장비가 있어도 다른 장비나 이 Mac의 조회는 늦어지지 않는다.
    func refreshRemotes(force: Bool) async {
        let changed = syncDevices()
        let list = remotes.map(\.device)
        await client.pruneRemotes(keeping: Set(list.map(\.addr)))
        guard !list.isEmpty else { return }
        let forceNow = force || changed
        let client = self.client
        await withTaskGroup(of: (String, LlmClient.RemotePoll).self) { group in
            for d in list {
                group.addTask { (d.addr, await client.remote(d, force: forceNow)) }
            }
            for await (addr, result) in group {
                guard let i = remotes.firstIndex(where: { $0.device.addr == addr }) else { continue }
                // 한 번에 바꿔 넣어 장비마다 화면을 한 번만 다시 그린다.
                var node = remotes[i].node
                switch result {
                case .skipped: continue
                case let .ok(snap):
                    node.online = true
                    node.error = nil
                    node.record(snap.hw)
                    node.setLlm(snap.llm)
                case let .failed(reason):
                    node.online = false
                    node.error = reason
                    node.setLlm(LlmSnapshot())
                }
                remotes[i].node = node
            }
        }
        onChange()
    }

    // MARK: 동작

    private func edit(_ which: ActiveNode, _ change: (inout NodeState) -> Void) {
        switch which {
        case .local:
            change(&local)
        case let .remote(addr):
            if let i = remotes.firstIndex(where: { $0.device.addr == addr }) {
                change(&remotes[i].node)
            }
        }
    }

    private func device(for which: ActiveNode) -> Device? {
        guard case let .remote(addr) = which else { return nil }
        return remotes.first { $0.device.addr == addr }?.device
    }

    private func notice(_ which: ActiveNode, _ text: String, seconds: TimeInterval = 12) {
        edit(which) {
            $0.notice = text
            $0.noticeUntil = Date().addingTimeInterval(seconds)
        }
    }

    private func job(_ label: String, _ work: @escaping (LlmClient) async throws -> Void) {
        let which = active
        guard node.busy == nil else { return notice(which, lang.text.busyNotice) }
        edit(which) {
            $0.busy = label
            $0.notice = nil
            $0.llm.state = .loading
            $0.llm.activeModel = label
        }
        onChange()
        Task {
            do {
                try await work(client)
                edit(which) { $0.busy = nil }
            } catch {
                notice(which, error.localizedDescription)
                // 기존 모델은 이미 내려갔을 수 있다. 정확한 상태는 바로 이어지는 조회가 채운다.
                edit(which) {
                    $0.busy = nil
                    $0.llm.state = .idle
                    $0.llm.activeModel = nil
                }
            }
            if which == .local {
                await refreshLlm(force: true)
            } else {
                await refreshRemotes(force: true)
            }
        }
    }

    func pick(_ m: InstalledModel) {
        sheet = .none
        let llm = node.llm
        let remoteDevice = device(for: active)
        let isRemote = remoteDevice != nil
        let swap = isRemote || Config.flag(Key.swapUnload)
        // 이 Mac은 GPU 권장 한도와 올라간 모델로, 원격은 그 장비가 알려 준 VRAM으로 계산한다.
        let shortage = memoryShortage(
            modelBytes: m.sizeBytes,
            totalMb: isRemote ? node.hw.vramTotalMb : gpuBudgetMb,
            usedMb: isRemote ? node.hw.vramUsedMb ?? 0 : llm.vramUsedMb,
            reclaimMb: swap ? llm.vramUsedMb : 0
        )
        if let s = shortage, !confirm(m, s) { return }
        job(m.name) { client in
            if let remoteDevice {
                try await client.remotePost(remoteDevice, "/llm/load", ["model": m.name, "provider": m.provider.rawValue])
            } else {
                try await client.load(m, replacing: swap ? llm.loaded : [])
            }
        }
    }

    private static func askUser(_ m: InstalledModel, _ s: (need: UInt64, free: UInt64), lang: Lang) -> Bool {
        let t = lang.text
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = t.memWarnTitle
        alert.informativeText = lang.memoryShortageBody(model: m.name, needGb: Double(s.need) / 1024, freeGb: Double(s.free) / 1024)
        alert.addButton(withTitle: t.cancel)
        alert.addButton(withTitle: t.loadAnyway)
        NSApp.activate(ignoringOtherApps: true)
        return alert.runModal() == .alertSecondButtonReturn
    }

    func unloadAll() {
        let loaded = node.llm.loaded
        guard node.llm.canUnload else { return }
        let remoteDevice = device(for: active)
        job(lang.text.unloadingModel) { client in
            if let remoteDevice {
                try await client.remotePost(remoteDevice, "/llm/unload", [:])
            } else {
                try await client.unload(loaded)
            }
        }
    }

    func toggleOllama() {
        let p = Process()
        if local.llm.ollamaOnline {
            p.executableURL = URL(fileURLWithPath: "/usr/bin/pkill")
            p.arguments = ["-f", "ollama serve"]
        } else {
            // Finder에서 띄운 앱의 PATH에는 Homebrew 경로가 없으므로 설치 위치를 직접 찾는다.
            let candidates = [
                "/opt/homebrew/bin/ollama", "/usr/local/bin/ollama", "/Applications/Ollama.app/Contents/Resources/ollama",
            ]
            guard let bin = candidates.first(where: FileManager.default.isExecutableFile(atPath:)) else {
                return notice(.local, lang.text.ollamaMissing)
            }
            p.executableURL = URL(fileURLWithPath: bin)
            p.arguments = ["serve"]
            p.standardOutput = FileHandle.nullDevice
            p.standardError = FileHandle.nullDevice
        }
        do { try p.run() } catch { return notice(.local, error.localizedDescription) }
        Task {
            try? await Task.sleep(for: .seconds(1.2))
            await refreshLlm(force: true)
        }
    }
}

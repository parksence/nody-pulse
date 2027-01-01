import AppKit
import Metal
import SwiftUI

enum NodeKind { case local, remote }

@MainActor
final class Store: ObservableObject {
    @Published var local = NodeState(name: "이 Mac")
    @Published var remote: NodeState?
    @Published var active = NodeKind.local
    @Published var compact = false
    @Published var pinned = true
    @Published var menuOpen = false
    @Published var gpuIndex = 0
    @Published var selfMb = 0.0
    @Published var update = UpdateState.none

    var isVisible = true
    var onChange: () -> Void = {}
    /// 메모리가 모자랄 것 같을 때 사용자에게 묻는다. 테스트에서는 바꿔 끼운다.
    var confirm: (InstalledModel, (need: UInt64, free: UInt64)) -> Bool = Store.askUser

    let updater = Updater(current: Bundle.main.bundleURL, version: appVersion, base: Config.text(Key.updateBase))
    private let client = LlmClient()
    private let telemetry = Telemetry()
    /// Apple Silicon에서 GPU가 무리 없이 쓸 수 있는 메모리
    private let gpuBudgetMb = MTLCreateSystemDefaultDevice().map { $0.recommendedMaxWorkingSetSize / 1_048_576 }

    var node: NodeState { active == .remote ? remote ?? local : local }

    func start() {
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

    private func sampleHardware() {
        local.record(telemetry.sample())
        selfMb = telemetry.selfMemoryMb()
        onChange()
    }

    /// 직접 눌러 확인했을 때 보여 줄 결과를 돌려준다.
    func checkUpdate() async -> String {
        do {
            update = try await updater.check()
        } catch {
            return error.localizedDescription
        }
        switch update {
        case .none: return "최신 버전(v\(appVersion))을 쓰고 있습니다"
        case let .ready(tag): return "\(tag) 업데이트가 준비됐습니다. 위젯에서 '다시 시작'을 누르면 적용됩니다"
        case let .manual(tag): return "\(tag) 버전이 나왔습니다. 이 위치에는 자동으로 설치할 수 없어 직접 내려받아야 합니다"
        }
    }

    func refreshLlm(force: Bool) async {
        async let localLlm = client.poll(force: force)
        let url = Config.url(Key.remoteURL)
        if url.isEmpty {
            remote = nil
            active = .local
        } else {
            let name = Config.text(Key.remoteName)
            if remote == nil { remote = NodeState(name: name) }
            remote?.name = name.isEmpty ? "원격" : name
            do {
                let snap = try await client.remote()
                remote?.online = true
                remote?.record(snap.hw)
                remote?.setLlm(snap.llm)
            } catch {
                remote?.online = false
                remote?.setLlm(LlmSnapshot())
                if active == .remote { notice(.remote, error.localizedDescription, seconds: 4) }
            }
        }
        local.setLlm(await localLlm)
        onChange()
    }

    // MARK: 동작

    private func edit(_ kind: NodeKind, _ change: (inout NodeState) -> Void) {
        if kind == .local {
            change(&local)
        } else if var r = remote {
            change(&r)
            remote = r
        }
    }

    private func notice(_ kind: NodeKind, _ text: String, seconds: TimeInterval = 12) {
        edit(kind) {
            $0.notice = text
            $0.noticeUntil = Date().addingTimeInterval(seconds)
        }
    }

    private func job(_ label: String, _ work: @escaping (LlmClient) async throws -> Void) {
        let kind = active
        guard node.busy == nil else { return notice(kind, "다른 모델 작업이 끝난 뒤 다시 시도해 주세요") }
        edit(kind) {
            $0.busy = label
            $0.notice = nil
            $0.llm.state = .loading
            $0.llm.activeModel = label
        }
        onChange()
        Task {
            do {
                try await work(client)
                edit(kind) { $0.busy = nil }
            } catch {
                notice(kind, error.localizedDescription)
                // 기존 모델은 이미 내려갔을 수 있다. 정확한 상태는 바로 이어지는 조회가 채운다.
                edit(kind) {
                    $0.busy = nil
                    $0.llm.state = .idle
                    $0.llm.activeModel = nil
                }
            }
            await refreshLlm(force: true)
        }
    }

    func pick(_ m: InstalledModel) {
        menuOpen = false
        let llm = node.llm
        let isRemote = active == .remote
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
            if isRemote {
                try await client.remotePost("/llm/load", ["model": m.name, "provider": m.provider.rawValue])
            } else {
                try await client.load(m, replacing: swap ? llm.loaded : [])
            }
        }
    }

    private static func askUser(_ m: InstalledModel, _ s: (need: UInt64, free: UInt64)) -> Bool {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "메모리가 부족할 수 있습니다"
        alert.informativeText = String(
            format: "%@에 약 %.1fGB가 필요한데 쓸 수 있는 양은 %.1fGB입니다. 느려지거나 실패할 수 있습니다.",
            m.name, Double(s.need) / 1024, Double(s.free) / 1024
        )
        alert.addButton(withTitle: "취소")
        alert.addButton(withTitle: "그래도 올리기")
        NSApp.activate(ignoringOtherApps: true)
        return alert.runModal() == .alertSecondButtonReturn
    }

    func unloadAll() {
        let loaded = node.llm.loaded
        guard node.llm.canUnload else { return }
        let isRemote = active == .remote
        job("모델 내리는 중") { client in
            if isRemote {
                try await client.remotePost("/llm/unload", [:])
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
                return notice(.local, "Ollama를 찾지 못했습니다. 설치되어 있는지 확인해 주세요")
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

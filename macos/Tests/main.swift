// 앱의 Store와 화면을 모의 서버(scripts/mocks.py)에 붙여 확인하고 화면을 PNG로 남긴다.
// 실행: macos/test-macos.sh [출력 폴더]
import AppKit
import SwiftUI

let appVersion = "0.3.0"
enum LoginItem {
    static var isOn: Bool { false }
    static func set(_ on: Bool) -> String? { nil }
}

func check(_ ok: Bool, _ what: String) {
    print(ok ? "ok   \(what)" : "FAIL \(what)")
    if !ok { exit(1) }
}

@MainActor func until(_ what: String, seconds: Double = 12, _ cond: () -> Bool) async {
    let end = Date().addingTimeInterval(seconds)
    while !cond(), Date() < end { try? await Task.sleep(for: .milliseconds(50)) }
    check(cond(), what)
}

@MainActor func shot(_ store: Store, _ name: String, dark: Bool = false) async {
    let view = NSHostingView(rootView: WidgetView(store: store))
    let window = NSWindow(contentRect: NSRect(origin: .zero, size: view.fittingSize), styleMask: .borderless, backing: .buffered, defer: false)
    window.isOpaque = false
    window.backgroundColor = .clear
    window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
    window.contentView = view
    try? await Task.sleep(for: .milliseconds(150))
    let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)!
    view.cacheDisplay(in: view.bounds, to: rep)
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]).appendingPathComponent("\(name).png"))
}

/// 깨진 파일은 거절하고, 온전한 파일이면 앱 번들을 바꾼다.
@MainActor func testUpdater() async {
    let sums = String(repeating: "a", count: 64) + "  NodyPulse-macOS.zip\n"
    check(Updater.expectedSha256(sums, file: "NodyPulse-macOS.zip") != nil && Updater.expectedSha256(sums, file: "x") == nil, "체크섬 목록 읽기")

    // test-macos.sh가 준비한 앱 사본과 릴리스 서버
    let app = URL(fileURLWithPath: CommandLine.arguments[2])
    let version = { NSDictionary(contentsOf: app.appendingPathComponent("Contents/Info.plist"))?["CFBundleShortVersionString"] as? String }
    let old = version()!
    let make = { (port: Int) in Updater(current: app, version: old, base: "http://127.0.0.1:\(port)") }

    do {
        _ = try await make(39501).check()
        check(false, "깨진 파일 거절")
    } catch {
        check(error.localizedDescription.contains("체크섬"), "깨진 파일 거절")
    }
    let same = Updater(current: app, version: "9.9.9", base: "http://127.0.0.1:39500")
    check((try? await same.check()) == UpdateState.none, "최신이면 받지 않음")
    let updater = make(39500)
    check((try? await updater.check()) == .ready("v9.9.9"), "받아서 검증")
    check(version() == old, "적용 전에는 그대로")
    do { try updater.install() } catch { check(false, "교체: \(error)") }
    check(version() == "9.9.9", "앱 교체")
    updater.relaunchAfterExit()
}

@MainActor func run() async {
    check(Version.isNewer("v0.10.0", than: "0.9.1") && !Version.isNewer("v0.2.0", than: "0.2.0") && !Version.isNewer("latest", than: "0.2.0"), "버전 비교")
    let gb: UInt64 = 1_073_741_824
    check(memoryShortage(modelBytes: 8 * gb, totalMb: 12288, usedMb: 9000, reclaimMb: 0) != nil, "메모리 부족 판단")
    check(memoryShortage(modelBytes: 8 * gb, totalMb: 12288, usedMb: 9000, reclaimMb: 8000) == nil, "내릴 모델을 뺀 계산")

    UserDefaults.standard.setVolatileDomain(Config.defaults.merging([
        Key.ollamaURL: "http://127.0.0.1:21434/", Key.lmStudioURL: "http://127.0.0.1:21234",
        Key.llamaCppURL: "http://127.0.0.1:28080", Key.vllmURL: "http://127.0.0.1:1",
        Key.remoteURL: "http://127.0.0.1:29434", Key.remoteToken: "wrong", Key.checkUpdates: false,
    ]) { $1 }, forName: UserDefaults.argumentDomain)

    let store = Store()
    var asked = 0
    var allow = true
    store.confirm = { _, _ in asked += 1; return allow }
    store.start()
    let names = { store.node.llm.loaded.map(\.name).sorted() }
    let model = { (name: String) in store.node.llm.installed.first { $0.name == name }! }

    await until("세 서버를 함께 찾음") { store.local.llm.endpointLabel == "Ollama · LM Studio · llama.cpp" }
    check(names() == ["Llama-3.1-8B-Q4_K_M", "qwen2.5-coder:14b"], "동시에 올라간 모델")
    check(store.local.llm.title == "qwen2.5-coder:14b +1", "모델 이름 옆 개수")
    await until("CPU·RAM 측정") { store.local.history.count >= 3 && store.local.hw.ramUsedMb > 0 }
    await shot(store, "0-loaded")
    await shot(store, "0-loaded-dark", dark: true)
    store.menuOpen = true
    await shot(store, "1-menu")
    await shot(store, "1-menu-dark", dark: true)
    store.menuOpen = false

    store.pick(model("slow:8b"))
    check(store.node.llm.state == .loading, "로드 중 표시")
    let before = store.local.history.count
    store.pick(model("mistral:7b"))
    check(store.node.visibleNotice != nil, "겹친 요청 거절")
    await until("로드 중에도 측정 계속") { store.local.history.count >= before + 2 && store.node.busy != nil }
    check(store.node.llm.state == .loading && store.node.llm.activeModel == "slow:8b", "조회가 로드 중 상태를 덮지 않음")
    await until("모델 교체") { store.node.busy == nil && names() == ["Llama-3.1-8B-Q4_K_M", "slow:8b"] }

    store.pick(model("zeta/lm-only-9b"))
    await until("LM Studio 모델로 교체") { names() == ["Llama-3.1-8B-Q4_K_M", "zeta/lm-only-9b"] }

    store.pick(model("broken:70b"))
    await until("실패 이유 표시") { store.node.visibleNotice?.contains("more system memory") == true }
    await shot(store, "2-error")

    await until("토큰이 틀리면 원격 꺼짐") { store.remote?.online == false }
    store.active = .remote
    await until("토큰 오류 문구") { store.node.visibleNotice?.contains("토큰") == true }
    var domain = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
    domain[Key.remoteToken] = "smoke-test-token-0123456789"
    UserDefaults.standard.setVolatileDomain(domain, forName: UserDefaults.argumentDomain)
    await until("토큰을 고치면 바로 연결") { store.remote?.online == true && store.node.hw.gpus.count == 2 }
    await until("원격 그래프") { store.node.history.count >= 2 }
    store.node.notice.map { _ in store.remote?.noticeUntil = .distantPast }
    await shot(store, "3-remote")
    await shot(store, "3-remote-dark", dark: true)

    allow = false
    let count = asked
    store.pick(model("qwen3:32b"))
    check(asked == count + 1 && store.node.busy == nil, "VRAM 부족 경고에서 취소")

    store.active = .local
    store.compact = true
    store.local.noticeUntil = .distantPast
    await shot(store, "4-mini")
    store.compact = false
    store.update = .ready("v9.9.9")
    await shot(store, "5-update")
    await testUpdater()
    print("PASS")
    exit(0)
}

NSApplication.shared.setActivationPolicy(.prohibited)
Task { @MainActor in await run() }
NSApplication.shared.run()

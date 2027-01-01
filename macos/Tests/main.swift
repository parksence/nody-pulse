// 앱의 Store와 화면을 모의 서버(scripts/mocks.py)에 붙여 확인하고 화면을 PNG로 남긴다.
// 실행: macos/test-macos.sh [출력 폴더]
import AppKit
import Combine
import SwiftUI

let appVersion = "0.4.0"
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
    await shot(WidgetView(store: store), name, dark: dark)
}

/// 화면에 띄우지 않아도 쓰고 있는 창처럼 그린다. 그러지 않으면 켜진 스위치가 회색으로 나온다.
final class ActiveWindow: NSWindow {
    override var isKeyWindow: Bool { true }
    override var isMainWindow: Bool { true }
    // 시험 프로그램은 앞에 나서지 않으므로, AppKit이 묻는 "쓰는 중인 모양"도 직접 답한다.
    @objc(_hasActiveAppearance) func hasActiveAppearance() -> Bool { true }
    @objc(_hasActiveControls) func hasActiveControls() -> Bool { true }
    @objc(_hasKeyAppearance) func hasKeyAppearance() -> Bool { true }
}

@MainActor func shot<V: View>(_ root: V, _ name: String, dark: Bool = false) async {
    let png = await render(host(root, dark: dark))
    try! png.write(to: URL(fileURLWithPath: CommandLine.arguments[1]).appendingPathComponent("\(name).png"))
}

@MainActor func render(_ window: NSWindow) async -> Data {
    let view = window.contentView!
    try? await Task.sleep(for: .milliseconds(150))
    let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds)!
    view.cacheDisplay(in: view.bounds, to: rep)
    return rep.representation(using: .png, properties: [:])!
}

@MainActor func host<V: View>(_ root: V, dark: Bool = false) -> NSWindow {
    let view = NSHostingView(rootView: root)
    let window = ActiveWindow(contentRect: NSRect(origin: .zero, size: view.fittingSize), styleMask: .borderless, backing: .buffered, defer: false)
    window.isOpaque = false
    window.backgroundColor = .clear
    window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
    window.contentView = view
    return window
}

/// 복사 안내는 공유가 켜져 있는 동안만, 그때 쓰던 언어로만 보인다.
@MainActor func testCopyNotice(_ store: Store, _ domain: inout [String: Any]) async {
    func set(_ key: String, _ value: Any) {
        domain[key] = value
        UserDefaults.standard.setVolatileDomain(domain, forName: UserDefaults.argumentDomain)
    }
    let plain = SettingsView(store: store, page: .devices)
    let noted = SettingsView(store: store, page: .devices, copyStatus: (true, store.lang.text.copiedLanShort))
    check(store.isSharing, "공유가 켜진 채로 안내 확인")
    await shot(noted, "settings-devices-copied")
    let window = host(noted)
    let (shown, without) = (await render(window), await render(host(plain)))
    check(shown != without, "공유 중에는 복사 안내가 보임")

    let language = domain[Key.language]!
    set(Key.language, "de")
    store.syncLanguage()
    let (switched, german) = (await render(window), await render(host(plain)))
    check(switched == german, "언어를 바꾸면 예전 언어 안내가 사라짐(REG-013)")
    set(Key.language, language)
    store.syncLanguage()

    set(Key.share, false)
    store.isSharing = false
    let offNoted = SettingsView(store: store, page: .devices, copyStatus: (true, store.lang.text.copiedLanShort))
    let offEmpty = SettingsView(store: store, page: .devices)
    let (off, offPlain) = (await render(host(offNoted)), await render(host(offEmpty)))
    check(off == offPlain, "공유가 꺼져 있으면 복사 안내를 숨김(REG-014)")
    store.isSharing = true
    set(Key.share, true)
}

func testDeviceCodes() {
    for (name, token) in [("거실 PC", "a1b2"), ("A/B@C %", "se/cr@et:1%"), ("열린 장비", "")] {
        let d = Device(name: name, addr: "100.64.1.2:19434", token: token)
        if case let .success(parsed) = Device.parse(d.code) {
            check(parsed == d, "연결 코드 왕복(\(name))")
        } else {
            check(false, "연결 코드 왕복(\(name))")
        }
    }
    if case let .success(d) = Device.parse(" nodypulse://tok@desk.local:19434/%EA%B1%B0%EC%8B%A4\n") {
        check(d.name == "거실" && d.url("/metrics") == "http://desk.local:19434/metrics", "연결 코드 해석")
    } else {
        check(false, "연결 코드 해석")
    }
    for bad in [
        "", "http://10.0.0.2:19434", "nodypulse://t@10.0.0.2", "nodypulse://t@10.0.0.2:0/x", "nodypulse://t@:19434/x",
        "nodypulse://t@evil.example?x=:80/a", "nodypulse://a%0d%0ab@10.0.0.2:1/x", "nodypulse://t@10.0.0.2:1/%zz",
    ] {
        if case .success = Device.parse(bad) { check(false, "잘못된 코드 거절(\(bad))") }
    }
    check(true, "잘못된 연결 코드 거절")
    let list = Device.parseList(["nodypulse://a@h:1/one", "oops", "nodypulse://b@h:1/two", "nodypulse://a@h:2/three"])
    check(list.map(\.name) == ["one", "three"], "중복·오류 줄 건너뛰기")
    let t1 = ShareNet.randomToken(), t2 = ShareNet.randomToken()
    check(t1?.count == 48 && t1 != t2, "난수 토큰 생성")
    check(ShareNet.isTailscale("100.101.2.3") && !ShareNet.isTailscale("100.128.0.1"), "Tailscale 대역 판별")
    check(Lang.resolve("auto", system: "ko-KR") == .ko && Lang.resolve("auto", system: "en-US") == .en &&
          Lang.resolve("auto", system: "ja-JP") == .ja && Lang.resolve("auto", system: "zh-Hans-CN") == .zhCn &&
          Lang.resolve("auto", system: "zh-Hant-TW") == .zhTw && Lang.resolve("auto", system: "es-ES") == .es &&
          Lang.resolve("auto", system: "de-DE") == .de && Lang.resolve("auto", system: "fr-FR") == .fr &&
          Lang.resolve("auto", system: "pt-BR") == .en && Lang.resolve("ja", system: "ko-KR") == .ja, "8개 언어 판별")
}

func httpStatus(_ url: String, token: String) async -> Int {
    guard let u = URL(string: url) else { return 0 }
    var req = URLRequest(url: u)
    req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
    do {
        let (_, resp) = try await URLSession.shared.data(for: req)
        return (resp as? HTTPURLResponse)?.statusCode ?? 0
    } catch {
        return 0
    }
}

/// 모의 Ollama가 경로마다 받은 조회 수
func mockGets() async -> [String: Int] {
    guard let (data, _) = try? await URLSession.shared.data(from: URL(string: "http://127.0.0.1:21434/_gets")!) else { return [:] }
    return (try? JSONDecoder().decode([String: Int].self, from: data)) ?? [:]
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
    testDeviceCodes()
    check(Version.isNewer("v0.10.0", than: "0.9.1") && !Version.isNewer("v0.2.0", than: "0.2.0") && !Version.isNewer("latest", than: "0.2.0"), "버전 비교")
    let gb: UInt64 = 1_073_741_824
    check(memoryShortage(modelBytes: 8 * gb, totalMb: 12288, usedMb: 9000, reclaimMb: 0) != nil, "메모리 부족 판단")
    check(memoryShortage(modelBytes: 8 * gb, totalMb: 12288, usedMb: 9000, reclaimMb: 8000) == nil, "내릴 모델을 뺀 계산")

    let agentBin = CommandLine.arguments.count > 3 ? CommandLine.arguments[3] : ""
    let gpuWrongCode = "nodypulse://wrong@127.0.0.1:29434/GPU%20Server"
    let gpuRightCode = "nodypulse://smoke-test-token-0123456789@127.0.0.1:29434/GPU%20Server"
    let macOfficeCode = "nodypulse://smoke-test-token-0123456789@127.0.0.1:39436/Office%20Mac"
    let offlineCode = "nodypulse://smoke-test-token-0123456789@127.0.0.1:29439/Studio%20PC"

    UserDefaults.standard.setVolatileDomain(Config.defaults.merging([
        Key.ollamaURL: "http://127.0.0.1:21434/", Key.lmStudioURL: "http://127.0.0.1:21234",
        Key.llamaCppURL: "http://127.0.0.1:28080", Key.vllmURL: "http://127.0.0.1:1",
        Key.devices: [gpuWrongCode], Key.checkUpdates: false, Key.agentBinary: agentBin,
        Key.share: false, Key.sharePort: 39436, Key.language: "ko",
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
    store.sheet = .models
    await shot(store, "1-menu")
    await shot(store, "1-menu-dark", dark: true)
    store.sheet = .none

    // 숨긴 동안에는 화면을 다시 그리지 않고, 다시 보이면 그사이 기록이 그래프에 이어진다.
    await store.refreshLlm(force: true)
    var redraws = 0
    let watch = store.objectWillChange.sink { redraws += 1 }
    let samples = store.local.history.count
    store.isVisible = false
    try? await Task.sleep(for: .seconds(4))
    check(redraws == 0, "숨긴 동안 다시 그리지 않음(REG-009)")
    store.isVisible = true
    check(redraws == 1 && store.local.history.count > samples, "다시 보이면 기록 이어짐")
    watch.cancel()

    let asked0 = await mockGets()
    for _ in 0..<3 { await store.refreshLlm(force: false) }
    let asked1 = await mockGets()
    check(asked1["/api/ps", default: 0] >= asked0["/api/ps", default: 0] + 3, "실행 중 모델은 매번 조회")
    check(asked1["/api/tags"] == asked0["/api/tags"], "설치 목록은 1분 동안 다시 묻지 않음")
    await store.refreshLlm(force: true)
    let asked2 = await mockGets()
    check(asked2["/api/tags", default: 0] > asked1["/api/tags", default: 0], "force면 설치 목록을 새로 받음")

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

    // --- 이 Mac 공유 (내장 nody-pulse-agent) ---
    var domain = UserDefaults.standard.volatileDomain(forName: UserDefaults.argumentDomain)
    if !agentBin.isEmpty && FileManager.default.isExecutableFile(atPath: agentBin) {
        domain[Key.share] = true
        domain[Key.shareToken] = "smoke-test-token-0123456789"
        UserDefaults.standard.setVolatileDomain(domain, forName: UserDefaults.argumentDomain)
        store.reloadSettings(force: true)
        await until("이 Mac 공유 시작") { store.isSharing }
        let okCode = await httpStatus("http://127.0.0.1:39436/metrics", token: "smoke-test-token-0123456789")
        let badCode = await httpStatus("http://127.0.0.1:39436/metrics", token: "wrong")
        check(okCode == 200 && badCode == 401, "공유 서버 응답과 토큰 인증")
    }

    // --- 여러 장비(4대) 연결·전환·오류 ---
    await until("토큰이 틀리면 원격 꺼짐") { store.remotes.first?.node.online == false && store.remotes.first?.node.error?.contains("토큰") == true }
    store.active = .remote("127.0.0.1:29434")
    domain[Key.devices] = [gpuRightCode, macOfficeCode, offlineCode]
    UserDefaults.standard.setVolatileDomain(domain, forName: UserDefaults.argumentDomain)
    store.reloadSettings(force: true)
    await until("토큰을 고치면 바로 연결") {
        store.remotes.first(where: { $0.device.addr == "127.0.0.1:29434" })?.node.online == true && store.node.hw.gpus.count == 2
    }
    await until("원격 그래프") { store.node.history.count >= 2 }
    await shot(store, "3-remote")
    for (page, name) in [(SettingsPage.models, "models"), (.general, "general"), (.devices, "devices")] {
        await shot(SettingsView(store: store, page: page), "settings-\(name)")
        await shot(SettingsView(store: store, page: page), "settings-\(name)-dark", dark: true)
    }
    await shot(SettingsView(store: store, showAddresses: true), "settings-addresses")
    await testCopyNotice(store, &domain)
    await shot(store, "3-remote-dark", dark: true)

    if store.isSharing {
        await until("이 Mac의 공유 서버에도 연결") { store.remotes.first { $0.device.addr == "127.0.0.1:39436" }?.node.online == true }
    }
    store.sheet = .devices
    await shot(store, "4-device-sheet")
    await shot(store, "4-device-sheet-dark", dark: true)
    store.sheet = .none

    allow = false
    let count = asked
    store.pick(model("qwen3:32b"))
    check(asked == count + 1 && store.node.busy == nil, "VRAM 부족 경고에서 취소")

    store.stopShare()
    store.active = .local
    store.compact = true
    store.local.noticeUntil = .distantPast
    await shot(store, "5-mini")
    store.compact = false
    store.update = .ready("v9.9.9")
    await shot(store, "6-update")
    for (code, file) in [("en", "7-en"), ("ja", "8-ja"), ("de", "9-de")] {
        domain[Key.language] = code
        UserDefaults.standard.setVolatileDomain(domain, forName: UserDefaults.argumentDomain)
        store.syncLanguage()
        await shot(store, file)
    }

    // 장비를 모두 지우면 원격 조회가 멈춰 쉬는 동안 깨어나지 않는다.
    check(store.remoteTask != nil, "장비가 있으면 원격 조회")
    domain[Key.devices] = [String]()
    UserDefaults.standard.setVolatileDomain(domain, forName: UserDefaults.argumentDomain)
    store.reloadSettings(force: true)
    check(store.remotes.isEmpty && store.remoteTask == nil, "장비가 없으면 원격 조회 중지(REG-009)")
    await testUpdater()
    print("PASS")
    exit(0)
}

NSApplication.shared.setActivationPolicy(.prohibited)
Task { @MainActor in await run() }
NSApplication.shared.run()

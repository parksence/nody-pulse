import AppKit
import Combine
import ServiceManagement
import SwiftUI

let appVersion = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.0.0"

enum LoginItem {
    static var isOn: Bool { SMAppService.mainApp.status == .enabled }

    /// 실패하면 이유를 돌려준다.
    static func set(_ on: Bool) -> String? {
        guard on != isOn else { return nil }
        do {
            try on ? SMAppService.mainApp.register() : SMAppService.mainApp.unregister()
            return nil
        } catch {
            return "설정하지 못했습니다: \(error.localizedDescription)"
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let store = Store()
    private var statusItem: NSStatusItem!
    private var panel: NSPanel!
    private var settings: NSWindow?
    /// 내용에 따라 높이가 바뀌어도 위쪽 모서리는 제자리에 있도록 기억한다.
    private var topLeft = NSPoint.zero
    private var lastSize = NSSize.zero
    private var shownIcon: LlmState?
    private var relaunch = false

    func applicationDidFinishLaunching(_ notification: Notification) {
        UserDefaults.standard.register(defaults: Config.defaults)
        NSApp.setActivationPolicy(.accessory)
        makeStatusItem()
        makePanel()
        store.onChange = { [weak self] in self?.updateStatusItem() }
        store.start()
        panel.orderFront(nil)
        applySettings()
        NotificationCenter.default.addObserver(self, selector: #selector(applySettings), name: UserDefaults.didChangeNotification, object: nil)
    }

    @objc private func applySettings() {
        let name: NSAppearance.Name? = ["light": .aqua, "dark": .darkAqua][Config.text(Key.theme)]
        if NSApp.appearance?.name != name {
            NSApp.appearance = name.flatMap(NSAppearance.init(named:))
        }
        store.reloadSettings()
        settings?.title = store.lang.text.settingsTitle
    }

    // MARK: 업데이트

    @objc private func applyUpdate() {
        guard case .ready = store.update else { NSWorkspace.shared.open(Version.releases); return }
        relaunch = true
        NSApp.terminate(nil)
    }

    /// 받아 둔 새 버전은 그냥 종료할 때도 바꿔 두어, 다음에 켤 때 바로 쓰게 한다.
    func applicationWillTerminate(_ notification: Notification) {
        store.stopShare()
        do { try store.updater.install() } catch {
            show(store.lang.text.updateApplyErr, error.localizedDescription)
        }
        if relaunch { store.updater.relaunchAfterExit() }
    }

    @objc private func checkUpdate() {
        Task { show(store.lang.text.updateTitle, await store.checkUpdate()) }
    }

    @objc private func copyShareCode() {
        let t = store.lang.text
        let res = store.copyConnectionCode()
        show(res.ok ? t.codeCopiedTitle : t.codeTitle, res.message)
    }

    private func show(_ title: String, _ text: String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = text
        NSApp.activate(ignoringOtherApps: true)
        alert.runModal()
    }

    // MARK: 메뉴 막대

    private func makeStatusItem() {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        guard let btn = statusItem.button else { return }
        btn.imagePosition = .imageLeading
        btn.target = self
        btn.action = #selector(statusClicked)
        btn.sendAction(on: [.leftMouseUp, .rightMouseUp])
        updateStatusItem()
    }

    private func updateStatusItem() {
        guard let btn = statusItem?.button else { return }
        let llm = store.local.llm
        if shownIcon != llm.state {
            shownIcon = llm.state
            btn.image = Self.icon(llm.state)
        }
        let title = " CPU \(store.latestHw.cpuPct)%"
        if btn.title != title { btn.title = title }
        let tip = llm.title ?? store.lang.text.noLoadedModel
        if btn.toolTip != tip { btn.toolTip = tip }
    }

    private static func icon(_ state: LlmState) -> NSImage {
        let img = NSImage(size: NSSize(width: 18, height: 16), flipped: true) { _ in
            let p = NSBezierPath()
            p.move(to: NSPoint(x: 1, y: 8.5))
            for (x, y) in [(5, 8.5), (7.5, 3), (11, 13.5), (13, 8.5), (17, 8.5)] { p.line(to: NSPoint(x: x, y: y)) }
            p.lineWidth = 2
            p.lineCapStyle = .round
            p.lineJoinStyle = .round
            NSColor(state.color).setStroke()
            p.stroke()
            return true
        }
        img.accessibilityDescription = "LLM \(state.label)"
        return img
    }

    @objc private func statusClicked() {
        let e = NSApp.currentEvent
        if e?.type == .rightMouseUp || e?.modifierFlags.contains(.control) == true {
            statusItem.menu = makeMenu()
            statusItem.button?.performClick(nil)
            statusItem.menu = nil
        } else {
            togglePanel()
        }
    }

    private func makeMenu() -> NSMenu {
        let menu = NSMenu()
        let lang = store.lang
        let t = lang.text
        func add(_ title: String, _ action: Selector?, to m: NSMenu, on: Bool = false, value: Any? = nil) {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = self
            item.state = on ? .on : .off
            item.representedObject = value
            m.addItem(item)
        }
        switch store.update {
        case .none: break
        case let .ready(tag): add(lang.menuRestartUpdate(tag), #selector(applyUpdate), to: menu)
        case let .manual(tag): add(lang.menuDownloadUpdate(tag), #selector(applyUpdate), to: menu)
        }
        if store.update != .none { menu.addItem(.separator()) }
        add(panel.isVisible ? t.hideWidget : t.showWidget, #selector(togglePanel), to: menu)
        if !store.remotes.isEmpty {
            let devicesMenu = NSMenu()
            for item in store.allNodes {
                add(item.node.name, #selector(pickDevice), to: devicesMenu, on: item.id == store.active, value: item.id)
            }
            add(t.selectDevice, nil, to: menu)
            menu.items.last?.submenu = devicesMenu
        }
        let models = NSMenu()
        let llm = store.node.llm
        for m in llm.installed {
            add("\(m.name)  \(m.sizeText)", #selector(pickModel), to: models, on: llm.isLoaded(m), value: m.id)
        }
        if models.items.isEmpty { add(t.noInstalledModels, nil, to: models) }
        add(t.changeModel, nil, to: menu)
        menu.items.last?.submenu = models
        add(t.unloadModel, #selector(unload), to: menu)
        add(store.local.llm.ollamaOnline ? t.stopOllama : t.startOllama, #selector(toggleOllama), to: menu)
        menu.addItem(.separator())
        add(t.autostartMac, #selector(toggleLogin), to: menu, on: LoginItem.isOn)
        if store.isSharing {
            add(t.copyMacCode, #selector(copyShareCode), to: menu)
        }
        add(t.settingsEllipsis, #selector(openSettings), to: menu)
        add(t.checkUpdates, #selector(checkUpdate), to: menu)
        add(t.quit, #selector(quit), to: menu)
        return menu
    }

    @objc private func pickDevice(_ item: NSMenuItem) {
        if let which = item.representedObject as? ActiveNode {
            store.active = which
            store.gpuIndex = 0
            store.sheet = .none
        }
    }

    @objc private func pickModel(_ item: NSMenuItem) {
        if let m = store.node.llm.installed.first(where: { $0.id == item.representedObject as? String }) { store.pick(m) }
    }

    @objc private func unload() { store.unloadAll() }
    @objc private func toggleOllama() { store.toggleOllama() }
    @objc private func quit() { NSApp.terminate(nil) }

    @objc private func toggleLogin() {
        guard let message = LoginItem.set(!LoginItem.isOn) else { return }
        show(store.lang.text.autostartTitle, message)
    }

    @objc private func openSettings() {
        if settings == nil {
            let w = NSWindow(contentViewController: NSHostingController(rootView: SettingsView(store: store)))
            w.title = store.lang.text.settingsTitle
            w.styleMask = [.titled, .closable]
            w.isReleasedWhenClosed = false
            w.delegate = self
            w.center()
            settings = w
        }
        settings?.title = store.lang.text.settingsTitle
        NSApp.activate(ignoringOtherApps: true)
        settings?.makeKeyAndOrderFront(nil)
    }

    /// 설정 화면과 그 그림 버퍼를 닫는 즉시 놓아 준다. 다음에 열 때 새로 만든다.
    func windowWillClose(_ notification: Notification) {
        guard let w = notification.object as? NSWindow, w === settings else { return }
        settings = nil
        // 닫는 중인 창의 내용을 지금 비우면 AppKit이 이어서 쓰다 죽을 수 있어 한 박자 미룬다.
        DispatchQueue.main.async { w.contentViewController = nil }
    }

    // MARK: 위젯 창

    private func makePanel() {
        let hosting = NSHostingView(rootView: WidgetView(
            store: store,
            actions: WidgetActions(
                pin: { [weak self] in self?.applyPin() },
                hide: { [weak self] in self?.togglePanel() },
                settings: { [weak self] in self?.openSettings() },
                update: { [weak self] in self?.applyUpdate() }
            )
        ))
        panel = NSPanel(
            contentRect: NSRect(origin: .zero, size: hosting.fittingSize),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.allowsToolTipsWhenApplicationIsInactive = true
        panel.isMovableByWindowBackground = true
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.contentView = hosting
        applyPin()

        topLeft = savedTopLeft() ?? {
            let f = NSScreen.main?.visibleFrame ?? .zero
            return NSPoint(x: f.maxX - panel.frame.width - 20, y: f.maxY - 20)
        }()
        panel.setFrameTopLeftPoint(topLeft)
        lastSize = panel.frame.size
        panel.delegate = self
    }

    /// 저장된 위치가 지금 연결된 화면 안일 때만 쓴다.
    private func savedTopLeft() -> NSPoint? {
        guard let raw = UserDefaults.standard.string(forKey: Key.topLeft) else { return nil }
        let p = NSPointFromString(raw)
        return NSScreen.screens.contains { $0.frame.contains(NSPoint(x: p.x + 40, y: p.y - 20)) } ? p : nil
    }

    private func applyPin() { panel.level = store.pinned ? .floating : .normal }

    func windowDidResize(_ notification: Notification) {
        guard notification.object as? NSWindow === panel else { return }
        lastSize = panel.frame.size
        panel.setFrameTopLeftPoint(topLeft)
    }

    func windowDidMove(_ notification: Notification) {
        // 높이가 바뀌면서 따라온 이동은 사용자가 옮긴 것이 아니다.
        guard notification.object as? NSWindow === panel, panel.frame.size == lastSize else { return }
        let now = NSPoint(x: panel.frame.minX, y: panel.frame.maxY)
        guard now != topLeft else { return }
        topLeft = now
        UserDefaults.standard.set(NSStringFromPoint(now), forKey: Key.topLeft)
    }

    @objc private func togglePanel() {
        store.isVisible = !panel.isVisible
        if panel.isVisible {
            panel.orderOut(nil)
        } else {
            panel.orderFront(nil)
            Task {
                await store.refreshLlm(force: true)
                await store.refreshRemotes(force: true)
            }
        }
    }
}

MainActor.assumeIsolated {
    let app = NSApplication.shared
    let delegate = AppDelegate()
    app.delegate = delegate
    app.run()
}

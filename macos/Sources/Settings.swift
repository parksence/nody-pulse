import Foundation

/// UserDefaults에 저장하는 설정. 실행할 때 `-ollamaURL http://...`처럼 인자로도 덮어쓸 수 있다.
enum Key {
    static let ollamaURL = "ollamaURL"
    static let lmStudioURL = "lmStudioURL"
    static let lmStudioToken = "lmStudioToken"
    static let llamaCppURL = "llamaCppURL"
    static let vllmURL = "vllmURL"
    static let devices = "devices"
    static let share = "share"
    static let sharePort = "sharePort"
    static let shareToken = "shareToken"
    static let agentBinary = "agentBinary"
    // v0.2까지 쓰던 항목
    static let remoteURL = "remoteURL"
    static let remoteToken = "remoteToken"
    static let remoteName = "remoteName"
    static let swapUnload = "swapUnload"
    static let checkUpdates = "checkUpdates"
    static let theme = "theme"
    static let language = "language"
    static let updateBase = "updateBase"
    static let topLeft = "panelTopLeft"
}

enum Config {
    static let defaults: [String: Any] = [
        Key.ollamaURL: "http://127.0.0.1:11434",
        Key.lmStudioURL: "http://127.0.0.1:1234",
        Key.llamaCppURL: "http://127.0.0.1:8080",
        Key.vllmURL: "http://127.0.0.1:8000",
        Key.share: false,
        Key.sharePort: ShareNet.defaultPort,
        Key.swapUnload: true,
        Key.checkUpdates: true,
        Key.theme: "auto",
        Key.language: "auto",
    ]

    static func text(_ key: String) -> String {
        (UserDefaults.standard.string(forKey: key) ?? "").trimmingCharacters(in: .whitespaces)
    }

    static func url(_ key: String) -> String {
        var s = text(key)
        while s.hasSuffix("/") { s.removeLast() }
        return s
    }

    static func flag(_ key: String) -> Bool { UserDefaults.standard.bool(forKey: key) }

    static func int(_ key: String, default fallback: Int) -> Int {
        let v = UserDefaults.standard.integer(forKey: key)
        return v > 0 ? v : fallback
    }

    static func base(_ p: Provider) -> String {
        switch p {
        case .ollama: return url(Key.ollamaURL)
        case .lmStudio: return url(Key.lmStudioURL)
        case .llamaCpp: return url(Key.llamaCppURL)
        case .vllm: return url(Key.vllmURL)
        }
    }

    /// v0.2의 단일 원격 설정이 남아 있으면 장비 목록으로 옮기고 예전 키는 지운다.
    static func migrateIfNeeded() {
        let stored = UserDefaults.standard.stringArray(forKey: Key.devices) ?? []
        guard stored.isEmpty, let legacy = legacyDevice() else { return }
        UserDefaults.standard.set([legacy.code], forKey: Key.devices)
        for key in [Key.remoteURL, Key.remoteToken, Key.remoteName] {
            UserDefaults.standard.removeObject(forKey: key)
        }
    }

    private static func legacyDevice() -> Device? {
        var addr = url(Key.remoteURL)
        if addr.hasPrefix("http://") { addr.removeFirst("http://".count) }
        guard !addr.isEmpty else { return nil }
        let name = text(Key.remoteName)
        let candidate = Device(name: name.isEmpty ? addr : name, addr: addr, token: text(Key.remoteToken))
        if case let .success(valid) = Device.parse(candidate.code) { return valid }
        return nil
    }

    static func devices() -> [Device] {
        let codes = UserDefaults.standard.stringArray(forKey: Key.devices) ?? []
        if !codes.isEmpty { return Device.parseList(codes) }
        return legacyDevice().map { [$0] } ?? []
    }

    static func setDevices(_ list: [Device]) {
        UserDefaults.standard.set(list.map(\.code), forKey: Key.devices)
        for key in [Key.remoteURL, Key.remoteToken, Key.remoteName] {
            UserDefaults.standard.removeObject(forKey: key)
        }
    }

    static func ensureShareToken() -> String? {
        let existing = text(Key.shareToken)
        if existing.count >= ShareNet.minToken { return existing }
        guard let token = ShareNet.randomToken() else { return nil }
        UserDefaults.standard.set(token, forKey: Key.shareToken)
        return token
    }
}

import Foundation

/// UserDefaults에 저장하는 설정. 실행할 때 `-ollamaURL http://...`처럼 인자로도 덮어쓸 수 있다.
enum Key {
    static let ollamaURL = "ollamaURL"
    static let lmStudioURL = "lmStudioURL"
    static let lmStudioToken = "lmStudioToken"
    static let llamaCppURL = "llamaCppURL"
    static let vllmURL = "vllmURL"
    static let remoteURL = "remoteURL"
    static let remoteToken = "remoteToken"
    static let remoteName = "remoteName"
    static let swapUnload = "swapUnload"
    static let checkUpdates = "checkUpdates"
    static let theme = "theme"
    static let updateBase = "updateBase"
    static let topLeft = "panelTopLeft"
}

enum Config {
    static let defaults: [String: Any] = [
        Key.ollamaURL: "http://127.0.0.1:11434",
        Key.lmStudioURL: "http://127.0.0.1:1234",
        Key.llamaCppURL: "http://127.0.0.1:8080",
        Key.vllmURL: "http://127.0.0.1:8000",
        Key.remoteName: "Windows PC",
        Key.swapUnload: true,
        Key.checkUpdates: true,
        Key.theme: "auto",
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

    static func base(_ p: Provider) -> String {
        switch p {
        case .ollama: return url(Key.ollamaURL)
        case .lmStudio: return url(Key.lmStudioURL)
        case .llamaCpp: return url(Key.llamaCppURL)
        case .vllm: return url(Key.vllmURL)
        }
    }
}

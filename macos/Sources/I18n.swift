import Foundation

/// 8개 언어(한국어·영어·일본어·중국어 간체/번체·스페인어·독일어·프랑스어) 문자열과 시스템 언어 판별.
enum Lang: String, CaseIterable {
    case ko = "ko"
    case en = "en"
    case ja = "ja"
    case zhCn = "zh-CN"
    case zhTw = "zh-TW"
    case es = "es"
    case de = "de"
    case fr = "fr"

    var nativeName: String {
        switch self {
        case .ko: return "한국어"
        case .en: return "English"
        case .ja: return "日本語"
        case .zhCn: return "简体中文"
        case .zhTw: return "繁體中文"
        case .es: return "Español"
        case .de: return "Deutsch"
        case .fr: return "Français"
        }
    }

    static func fromLocale(_ tag: String) -> Lang {
        let lower = tag.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "_", with: "-")
            .lowercased()
        if lower.hasPrefix("ko") { return .ko }
        if lower.hasPrefix("ja") { return .ja }
        if lower.hasPrefix("zh") {
            if lower.contains("hant") || lower.contains("-tw") || lower.contains("-hk") || lower.contains("-mo") {
                return .zhTw
            }
            return .zhCn
        }
        if lower.hasPrefix("es") { return .es }
        if lower.hasPrefix("de") { return .de }
        if lower.hasPrefix("fr") { return .fr }
        return .en
    }

    static func resolve(_ setting: String, system: String = Locale.preferredLanguages.first ?? "en") -> Lang {
        let s = setting.trimmingCharacters(in: .whitespacesAndNewlines)
        if s.isEmpty || s.caseInsensitiveCompare("auto") == .orderedSame {
            return fromLocale(system)
        }
        return fromLocale(s)
    }

    var text: LangText {
        switch self {
        case .ko: return .ko
        case .en: return .en
        case .ja: return .ja
        case .zhCn: return .zhCn
        case .zhTw: return .zhTw
        case .es: return .es
        case .de: return .de
        case .fr: return .fr
        }
    }

    func statusLabel(_ state: LlmState) -> String {
        let t = text
        switch state {
        case .loaded: return t.statusLoaded
        case .loading: return t.statusLoading
        case .idle: return t.statusIdle
        case .offline: return t.statusOffline
        }
    }

    func installedCount(_ n: Int) -> String {
        switch self {
        case .ko: return "설치된 모델 \(n)개"
        case .en: return n == 1 ? "1 model installed" : "\(n) models installed"
        case .ja: return "インストール済み \(n)件"
        case .zhCn: return "已安装 \(n) 个模型"
        case .zhTw: return "已安裝 \(n) 個模型"
        case .es: return n == 1 ? "1 modelo instalado" : "\(n) modelos instalados"
        case .de: return n == 1 ? "1 Modell installiert" : "\(n) Modelle installiert"
        case .fr: return n == 1 ? "1 modèle installé" : "\(n) modèles installés"
        }
    }

    func sheetInstalledCount(_ n: Int) -> String {
        switch self {
        case .ko: return "\(n)개 설치됨"
        case .en: return "\(n) installed"
        case .ja: return "\(n)件"
        case .zhCn: return "共 \(n) 个"
        case .zhTw: return "共 \(n) 個"
        case .es: return "\(n) instalados"
        case .de: return "\(n) installiert"
        case .fr: return "\(n) installés"
        }
    }

    func devicesBarCount(_ n: Int) -> String {
        switch self {
        case .ko: return "장비 \(n)대"
        case .en: return "\(n) devices"
        case .ja: return "\(n)台"
        case .zhCn: return "\(n) 台设备"
        case .zhTw: return "\(n) 台裝置"
        case .es: return "\(n) equipos"
        case .de: return "\(n) Geräte"
        case .fr: return "\(n) appareils"
        }
    }

    func devicesShortCount(_ n: Int) -> String {
        switch self {
        case .ko: return "\(n)대"
        case .en, .es, .de, .fr: return "\(n)"
        case .ja: return "\(n)台"
        case .zhCn, .zhTw: return "\(n) 台"
        }
    }

    func untilTime(_ until: Substring) -> String {
        switch self {
        case .ko: return "\(until)까지 유지"
        case .en: return "until \(until)"
        case .ja: return "\(until)まで維持"
        case .zhCn: return "保持至 \(until)"
        case .zhTw: return "維持至 \(until)"
        case .es: return "hasta \(until)"
        case .de: return "bis \(until)"
        case .fr: return "jusqu'à \(until)"
        }
    }

    func cores(_ raw: String) -> String {
        guard raw.hasSuffix(" cores") else { return raw }
        let n = raw.dropLast(" cores".count)
        switch self {
        case .ko: return "\(n)코어"
        case .en: return "\(n) cores"
        case .ja: return "\(n)コア"
        case .zhCn, .zhTw: return "\(n) 核心"
        case .es: return "\(n) núcleos"
        case .de: return "\(n) Kerne"
        case .fr: return "\(n) cœurs"
        }
    }

    func updateReady(_ tag: String) -> String {
        switch self {
        case .ko: return "\(tag) 업데이트 준비 완료"
        case .en: return "\(tag) ready to install"
        case .ja: return "\(tag) の準備完了"
        case .zhCn: return "\(tag) 更新已就绪"
        case .zhTw: return "\(tag) 更新已就緒"
        case .es: return "\(tag) listo para instalar"
        case .de: return "\(tag) bereit"
        case .fr: return "\(tag) prêt"
        }
    }

    func updateManual(_ tag: String) -> String {
        switch self {
        case .ko: return "새 버전 \(tag)"
        case .en: return "New version \(tag)"
        case .ja: return "新バージョン \(tag)"
        case .zhCn: return "新版本 \(tag)"
        case .zhTw: return "新版本 \(tag)"
        case .es: return "Nueva versión \(tag)"
        case .de: return "Neue Version \(tag)"
        case .fr: return "Nouvelle version \(tag)"
        }
    }

    func menuRestartUpdate(_ tag: String) -> String {
        switch self {
        case .ko: return "다시 시작해 \(tag)로 업데이트"
        case .en: return "Restart to update to \(tag)"
        case .ja: return "再起動して \(tag) に更新"
        case .zhCn: return "重启并更新到 \(tag)"
        case .zhTw: return "重新啟動並更新至 \(tag)"
        case .es: return "Reiniciar para actualizar a \(tag)"
        case .de: return "Neu starten für Update auf \(tag)"
        case .fr: return "Redémarrer pour passer à \(tag)"
        }
    }

    func menuDownloadUpdate(_ tag: String) -> String {
        switch self {
        case .ko: return "새 버전 \(tag) 내려받기"
        case .en: return "Download \(tag)"
        case .ja: return "新バージョン \(tag) をダウンロード"
        case .zhCn: return "下载新版本 \(tag)"
        case .zhTw: return "下載新版本 \(tag)"
        case .es: return "Descargar \(tag)"
        case .de: return "\(tag) herunterladen"
        case .fr: return "Télécharger \(tag)"
        }
    }

    func updateUpToDate(_ ver: String) -> String {
        switch self {
        case .ko: return "최신 버전(v\(ver))을 쓰고 있습니다"
        case .en: return "You're up to date (v\(ver))."
        case .ja: return "最新バージョン (v\(ver)) です。"
        case .zhCn: return "已是最新版本 (v\(ver))。"
        case .zhTw: return "已是最新版本 (v\(ver))。"
        case .es: return "Ya tienes la última versión (v\(ver))."
        case .de: return "Du nutzt die neueste Version (v\(ver))."
        case .fr: return "Vous utilisez la dernière version (v\(ver))."
        }
    }

    func updateReadyMsg(_ tag: String) -> String {
        switch self {
        case .ko: return "\(tag) 업데이트가 준비됐습니다. 위젯에서 '다시 시작'을 누르면 적용됩니다"
        case .en: return "\(tag) is ready. Click Restart in the widget to apply it."
        case .ja: return "\(tag) の準備ができました。ウィジェットの「再起動」で適用されます。"
        case .zhCn: return "\(tag) 已准备就绪，点击小组件中的“重启”即可应用。"
        case .zhTw: return "\(tag) 已準備就緒，點擊小工具中的「重新啟動」即可套用。"
        case .es: return "\(tag) está listo. Pulsa Reiniciar en el widget para aplicarlo."
        case .de: return "\(tag) ist bereit. Klicke im Widget auf Neu starten."
        case .fr: return "\(tag) est prêt. Cliquez sur Redémarrer dans le widget."
        }
    }

    func updateManualMsg(_ tag: String) -> String {
        switch self {
        case .ko: return "\(tag) 버전이 나왔습니다. 이 위치에는 자동으로 설치할 수 없어 직접 내려받아야 합니다"
        case .en: return "\(tag) is available, but this folder is read-only. Please download it manually."
        case .ja: return "\(tag) が公開されました。この場所には自動インストールできないため手動でダウンロードしてください。"
        case .zhCn: return "发现新版本 \(tag)，但当前目录无写入权限，请手动下载。"
        case .zhTw: return "有新版本 \(tag)，但目前位置無法自動安裝，請手動下載。"
        case .es: return "\(tag) está disponible, pero esta ubicación requiere descarga manual."
        case .de: return "\(tag) ist verfügbar, muss aber an diesem Ort manuell geladen werden."
        case .fr: return "\(tag) est disponible, mais doit être téléchargé manuellement ici."
        }
    }

    func memoryShortageBody(model: String, needGb: Double, freeGb: Double) -> String {
        switch self {
        case .ko: return String(format: "%@에 약 %.1fGB가 필요한데 쓸 수 있는 양은 %.1fGB입니다. 느려지거나 실패할 수 있습니다.", model, needGb, freeGb)
        case .en: return String(format: "%@ needs about %.1fGB, but only %.1fGB is available. It may run slowly or fail.", model, needGb, freeGb)
        case .ja: return String(format: "%@ には約%.1fGB必要ですが、空きは%.1fGBです。遅くなったり失敗する可能性があります。", model, needGb, freeGb)
        case .zhCn: return String(format: "%@ 约需 %.1fGB，但可用内存仅 %.1fGB，可能会变慢或失败。", model, needGb, freeGb)
        case .zhTw: return String(format: "%@ 約需 %.1fGB，但可用記憶體僅 %.1fGB，可能會變慢或失敗。", model, needGb, freeGb)
        case .es: return String(format: "%@ necesita unos %.1fGB, pero solo hay %.1fGB disponibles. Puede ir lento o fallar.", model, needGb, freeGb)
        case .de: return String(format: "%@ benötigt ca. %.1fGB, aber nur %.1fGB sind frei. Es kann langsam laufen oder fehlschlagen.", model, needGb, freeGb)
        case .fr: return String(format: "%@ nécessite environ %.1fGo, mais seulement %.1fGo sont disponibles. Cela peut ralentir ou échouer.", model, needGb, freeGb)
        }
    }
}

struct LangText {
    let thisMac: String
    let statusLoaded: String
    let statusLoading: String
    let statusIdle: String
    let statusOffline: String
    let noLoadedModel: String
    let noLlmRunning: String
    let deviceOffline: String
    let searchingServers: String
    let waitingResponse: String
    let startOllama: String
    let stopOllama: String
    let openConnSettings: String
    let pleaseWait: String
    let changeModel: String
    let selectModel: String
    let unload: String
    let unloadingModel: String
    let memory: String
    let unifiedMemory: String
    let widgetLabel: String
    let noSwitchableModels: String
    let noInstalledModels: String
    let selectDevice: String
    let disconnected: String
    let restart: String
    let download: String
    let hide: String
    let unpin: String
    let pin: String
    let expand: String
    let compact: String
    let settings: String
    let settingsEllipsis: String
    let close: String
    let hideWidget: String
    let showWidget: String
    let unloadModel: String
    let autostartMac: String
    let copyMacCode: String
    let checkUpdates: String
    let quit: String
    let settingsTitle: String
    let secDevices: String
    let secShareMac: String
    let secLlm: String
    let secBehavior: String
    let noDevicesYet: String
    let codeLabel: String
    let add: String
    let remove: String
    let chkShareMac: String
    let shareNoteMac: String
    let copyCodeBtn: String
    let lmToken: String
    let themeLabel: String
    let languageLabel: String
    let langAuto: String
    let themeAutoMac: String
    let themeLight: String
    let themeDark: String
    let chkSwap: String
    let chkUpdates: String
    let settingsFooterMac: String
    let errBadCode: String
    let codeTitle: String
    let codeCopiedTitle: String
    let shareNotOn: String
    let noNetworkAddr: String
    let copiedTailscaleShort: String
    let copiedLanShort: String
    let memWarnTitle: String
    let cancel: String
    let loadAnyway: String
    let busyNotice: String
    let ollamaMissing: String
    let updateTitle: String
    let updateApplyErr: String
    let autostartTitle: String

    static let ko = LangText(
        thisMac: "이 Mac", statusLoaded: "사용 중", statusLoading: "불러오는 중", statusIdle: "대기 중", statusOffline: "꺼짐",
        noLoadedModel: "올려 둔 모델 없음", noLlmRunning: "실행 중인 LLM 없음", deviceOffline: "장비에 연결되지 않음",
        searchingServers: "Ollama, LM Studio, llama.cpp, vLLM을 찾고 있습니다", waitingResponse: "응답을 기다리는 중입니다",
        startOllama: "Ollama 시작", stopOllama: "Ollama 중지", openConnSettings: "연결 설정 열기",
        pleaseWait: "잠시만 기다려 주세요", changeModel: "모델 변경", selectModel: "모델 선택", unload: "내리기",
        unloadingModel: "모델 내리는 중", memory: "메모리", unifiedMemory: "통합 메모리", widgetLabel: "위젯",
        noSwitchableModels: "바꿀 수 있는 설치 모델이 없습니다", noInstalledModels: "설치된 모델 없음",
        selectDevice: "장비 선택", disconnected: "연결 안 됨", restart: "다시 시작", download: "내려받기",
        hide: "숨기기", unpin: "항상 위 끄기", pin: "항상 위에 표시", expand: "자세히 보기", compact: "간단히 보기",
        settings: "설정", settingsEllipsis: "설정…", close: "닫기", hideWidget: "위젯 숨기기", showWidget: "위젯 보이기",
        unloadModel: "모델 내리기", autostartMac: "로그인할 때 함께 실행", copyMacCode: "이 Mac의 연결 코드 복사",
        checkUpdates: "업데이트 확인", quit: "종료", settingsTitle: "Nody Pulse 설정",
        secDevices: "함께 볼 장비", secShareMac: "이 Mac 공유", secLlm: "로컬 LLM 서버", secBehavior: "동작",
        noDevicesYet: "등록된 다른 장비가 없습니다. 다른 장비에서 복사한 연결 코드를 아래에 붙여 넣으세요.",
        codeLabel: "연결 코드", add: "추가", remove: "삭제",
        chkShareMac: "다른 장비에서 이 Mac을 보고 모델을 바꿀 수 있게 허용",
        shareNoteMac: "켜면 연결 코드가 복사됩니다. 그 코드를 다른 장비의 설정에 붙여 넣으세요. 같은 공유기나 Tailscale 안에서만 연결됩니다.",
        copyCodeBtn: "연결 코드 복사", lmToken: "LM Studio 토큰", themeLabel: "화면 모드", languageLabel: "언어",
        langAuto: "시스템 언어에 맞춤", themeAutoMac: "macOS 설정에 맞춤", themeLight: "밝게", themeDark: "어둡게",
        chkSwap: "모델을 바꿀 때 기존 모델을 먼저 내리기", chkUpdates: "새 버전 자동으로 받아 두기",
        settingsFooterMac: "바꾸면 바로 반영됩니다. 연결 코드를 아는 사람은 이 Mac의 모델을 바꿀 수 있으니 공개하지 마세요.",
        errBadCode: "연결 코드가 올바르지 않습니다. nodypulse://로 시작하는 코드를 그대로 붙여 넣어 주세요.",
        codeTitle: "연결 코드", codeCopiedTitle: "연결 코드를 복사했습니다", shareNotOn: "공유가 켜져 있지 않습니다.",
        noNetworkAddr: "이 Mac의 네트워크 주소를 찾지 못했습니다. 인터넷 연결을 확인해 주세요.",
        copiedTailscaleShort: "연결 코드를 복사했습니다. 같은 Tailscale 네트워크라면 밖에서도 연결됩니다.",
        copiedLanShort: "연결 코드를 복사했습니다. 같은 공유기 안에서만 연결됩니다.",
        memWarnTitle: "메모리가 부족할 수 있습니다", cancel: "취소", loadAnyway: "그래도 올리기",
        busyNotice: "다른 모델 작업이 끝난 뒤 다시 시도해 주세요",
        ollamaMissing: "Ollama를 찾지 못했습니다. 설치되어 있는지 확인해 주세요",
        updateTitle: "업데이트", updateApplyErr: "업데이트를 적용하지 못해 지금 버전을 그대로 씁니다",
        autostartTitle: "자동 실행"
    )

    static let en = LangText(
        thisMac: "This Mac", statusLoaded: "Active", statusLoading: "Loading", statusIdle: "Idle", statusOffline: "Offline",
        noLoadedModel: "No model loaded", noLlmRunning: "No local LLM running", deviceOffline: "Device unreachable",
        searchingServers: "Looking for Ollama, LM Studio, llama.cpp, vLLM", waitingResponse: "Waiting for response",
        startOllama: "Start Ollama", stopOllama: "Stop Ollama", openConnSettings: "Connection settings",
        pleaseWait: "Please wait…", changeModel: "Change model", selectModel: "Select model", unload: "Unload",
        unloadingModel: "Unloading model", memory: "Memory", unifiedMemory: "Unified Memory", widgetLabel: "Widget",
        noSwitchableModels: "No switchable models installed", noInstalledModels: "No models installed",
        selectDevice: "Select device", disconnected: "Offline", restart: "Restart", download: "Download",
        hide: "Hide", unpin: "Unpin", pin: "Always on top", expand: "Expand", compact: "Compact view",
        settings: "Settings", settingsEllipsis: "Settings…", close: "Close", hideWidget: "Hide widget", showWidget: "Show widget",
        unloadModel: "Unload model", autostartMac: "Launch at login", copyMacCode: "Copy this Mac's connection code",
        checkUpdates: "Check for updates", quit: "Quit", settingsTitle: "Nody Pulse Settings",
        secDevices: "Connected devices", secShareMac: "Share this Mac", secLlm: "Local LLM servers", secBehavior: "General",
        noDevicesYet: "No other devices added. Paste a connection code copied from another device below.",
        codeLabel: "Connection code", add: "Add", remove: "Remove",
        chkShareMac: "Allow other devices to monitor and switch models",
        shareNoteMac: "Turn on to copy the connection code. Paste it into Settings on another device. Works on the same LAN or Tailscale.",
        copyCodeBtn: "Copy connection code", lmToken: "LM Studio token", themeLabel: "Appearance", languageLabel: "Language",
        langAuto: "Match system", themeAutoMac: "Match macOS", themeLight: "Light", themeDark: "Dark",
        chkSwap: "Unload current model before switching", chkUpdates: "Download updates automatically",
        settingsFooterMac: "Changes apply immediately. Anyone with your connection code can switch models on this Mac—keep it private.",
        errBadCode: "Invalid connection code. Paste the full nodypulse:// code.",
        codeTitle: "Connection code", codeCopiedTitle: "Connection code copied", shareNotOn: "Sharing is not enabled.",
        noNetworkAddr: "Could not find a network address. Check your network connection.",
        copiedTailscaleShort: "Connection code copied. Works anywhere on the same Tailscale network.",
        copiedLanShort: "Connection code copied. Works on the same local network.",
        memWarnTitle: "Not enough memory", cancel: "Cancel", loadAnyway: "Load anyway",
        busyNotice: "Wait for the current model operation to finish",
        ollamaMissing: "Ollama not found. Check that it is installed",
        updateTitle: "Updates", updateApplyErr: "Could not apply the update; keeping the current version",
        autostartTitle: "Launch at login"
    )

    static let ja = LangText(
        thisMac: "このMac", statusLoaded: "使用中", statusLoading: "読込中", statusIdle: "待機中", statusOffline: "オフライン",
        noLoadedModel: "モデル未読込", noLlmRunning: "実行中のLLMなし", deviceOffline: "接続できません",
        searchingServers: "Ollama・LM Studio・llama.cpp・vLLMを検索中", waitingResponse: "応答を待っています",
        startOllama: "Ollamaを開始", stopOllama: "Ollamaを停止", openConnSettings: "接続設定を開く",
        pleaseWait: "しばらくお待ちください", changeModel: "モデル変更", selectModel: "モデル選択", unload: "解放",
        unloadingModel: "モデルを解放中", memory: "メモリ", unifiedMemory: "ユニファイドメモリ", widgetLabel: "ウィジェット",
        noSwitchableModels: "切替可能なモデルがありません", noInstalledModels: "インストール済みモデルなし",
        selectDevice: "デバイス選択", disconnected: "未接続", restart: "再起動", download: "ダウンロード",
        hide: "隠す", unpin: "最前面を解除", pin: "常に最前面に表示", expand: "詳細表示", compact: "ミニ表示",
        settings: "設定", settingsEllipsis: "設定…", close: "閉じる", hideWidget: "ウィジェットを隠す", showWidget: "ウィジェットを表示",
        unloadModel: "モデルを解放", autostartMac: "ログイン時に起動", copyMacCode: "このMacの接続コードをコピー",
        checkUpdates: "アップデートを確認", quit: "終了", settingsTitle: "Nody Pulse 設定",
        secDevices: "連携デバイス", secShareMac: "このMacを共有", secLlm: "ローカルLLMサーバー", secBehavior: "動作",
        noDevicesYet: "他のデバイスは登録されていません。別のデバイスでコピーした接続コードを下に貼り付けてください。",
        codeLabel: "接続コード", add: "追加", remove: "削除",
        chkShareMac: "他のデバイスから監視・モデル切替を許可",
        shareNoteMac: "オンにすると接続コードがコピーされます。他のデバイスの設定に貼り付けてください。同一LANまたはTailscale内で接続できます。",
        copyCodeBtn: "接続コードをコピー", lmToken: "LM Studioトークン", themeLabel: "外観", languageLabel: "言語",
        langAuto: "システムに合わせる", themeAutoMac: "macOSに合わせる", themeLight: "ライト", themeDark: "ダーク",
        chkSwap: "切替前に現在のモデルを解放", chkUpdates: "アップデートを自動ダウンロード",
        settingsFooterMac: "変更はすぐに反映されます。接続コードを知る人はこのMacのモデルを変更できるため公開しないでください。",
        errBadCode: "接続コードが正しくありません。nodypulse:// で始まるコードをそのまま貼り付けてください。",
        codeTitle: "接続コード", codeCopiedTitle: "接続コードをコピーしました", shareNotOn: "共有がオンになっていません。",
        noNetworkAddr: "ネットワークアドレスを取得できませんでした。接続を確認してください。",
        copiedTailscaleShort: "接続コードをコピーしました。同じTailscaleネットワーク内なら外出先からも接続できます。",
        copiedLanShort: "接続コードをコピーしました。同じローカルネットワーク内でのみ接続できます。",
        memWarnTitle: "メモリ不足の可能性があります", cancel: "キャンセル", loadAnyway: "そのまま読み込む",
        busyNotice: "他のモデル処理が終わってから再試行してください",
        ollamaMissing: "Ollamaが見つかりません。インストールを確認してください",
        updateTitle: "アップデート", updateApplyErr: "アップデートを適用できなかったため現在のバージョンを使用します",
        autostartTitle: "自動起動"
    )

    static let zhCn = LangText(
        thisMac: "这台 Mac", statusLoaded: "运行中", statusLoading: "加载中", statusIdle: "空闲", statusOffline: "离线",
        noLoadedModel: "未加载模型", noLlmRunning: "未运行本地 LLM", deviceOffline: "无法连接到设备",
        searchingServers: "正在查找 Ollama、LM Studio、llama.cpp、vLLM", waitingResponse: "正在等待响应",
        startOllama: "启动 Ollama", stopOllama: "停止 Ollama", openConnSettings: "打开连接设置",
        pleaseWait: "请稍候…", changeModel: "切换模型", selectModel: "选择模型", unload: "卸载",
        unloadingModel: "正在卸载模型", memory: "内存", unifiedMemory: "统一内存", widgetLabel: "小组件",
        noSwitchableModels: "没有可切换的已安装模型", noInstalledModels: "未安装模型",
        selectDevice: "选择设备", disconnected: "未连接", restart: "重启", download: "下载",
        hide: "隐藏", unpin: "取消置顶", pin: "置顶显示", expand: "展开视图", compact: "精简视图",
        settings: "设置", settingsEllipsis: "设置…", close: "关闭", hideWidget: "隐藏小组件", showWidget: "显示小组件",
        unloadModel: "卸载模型", autostartMac: "登录时启动", copyMacCode: "复制此 Mac 连接码",
        checkUpdates: "检查更新", quit: "退出", settingsTitle: "Nody Pulse 设置",
        secDevices: "关联设备", secShareMac: "共享此 Mac", secLlm: "本地 LLM 服务", secBehavior: "常规",
        noDevicesYet: "尚未添加其他设备。请在下方粘贴从其他设备复制的连接码。",
        codeLabel: "连接码", add: "添加", remove: "删除",
        chkShareMac: "允许其他设备监控并切换此 Mac 模型",
        shareNoteMac: "开启后将复制连接码，将其粘贴到其他设备的设置中即可。仅限同一局域网或 Tailscale 内连接。",
        copyCodeBtn: "复制连接码", lmToken: "LM Studio 令牌", themeLabel: "外观", languageLabel: "语言",
        langAuto: "跟随系统", themeAutoMac: "跟随 macOS", themeLight: "浅色", themeDark: "深色",
        chkSwap: "切换前先卸载当前模型", chkUpdates: "自动下载新版本",
        settingsFooterMac: "更改会立即生效。拥有连接码的人可以切换此 Mac 的模型，请勿公开。",
        errBadCode: "连接码无效，请完整粘贴以 nodypulse:// 开头的连接码。",
        codeTitle: "连接码", codeCopiedTitle: "已复制连接码", shareNotOn: "尚未开启共享。",
        noNetworkAddr: "无法获取网络地址，请检查网络连接。",
        copiedTailscaleShort: "已复制连接码。同一 Tailscale 网络内随时可连接。",
        copiedLanShort: "已复制连接码。仅限同一局域网内连接。",
        memWarnTitle: "内存可能不足", cancel: "取消", loadAnyway: "仍要加载",
        busyNotice: "请等待当前模型操作完成后再试",
        ollamaMissing: "未找到 Ollama，请确认是否已安装",
        updateTitle: "更新", updateApplyErr: "无法应用更新，将继续使用当前版本",
        autostartTitle: "登录启动"
    )

    static let zhTw = LangText(
        thisMac: "這台 Mac", statusLoaded: "使用中", statusLoading: "載入中", statusIdle: "閒置", statusOffline: "離線",
        noLoadedModel: "未載入模型", noLlmRunning: "未執行本機 LLM", deviceOffline: "無法連線至裝置",
        searchingServers: "正在尋找 Ollama、LM Studio、llama.cpp、vLLM", waitingResponse: "正在等待回應",
        startOllama: "啟動 Ollama", stopOllama: "停止 Ollama", openConnSettings: "開啟連線設定",
        pleaseWait: "請稍候…", changeModel: "切換模型", selectModel: "選擇模型", unload: "卸載",
        unloadingModel: "正在卸載模型", memory: "記憶體", unifiedMemory: "統一記憶體", widgetLabel: "小工具",
        noSwitchableModels: "沒有可切換的已安裝模型", noInstalledModels: "未安裝模型",
        selectDevice: "選擇裝置", disconnected: "未連線", restart: "重新啟動", download: "下載",
        hide: "隱藏", unpin: "取消釘選", pin: "保持在最上層", expand: "詳細檢視", compact: "精簡檢視",
        settings: "設定", settingsEllipsis: "設定…", close: "關閉", hideWidget: "隱藏小工具", showWidget: "顯示小工具",
        unloadModel: "卸載模型", autostartMac: "登入時啟動", copyMacCode: "複製這台 Mac 的連線碼",
        checkUpdates: "檢查更新", quit: "結束", settingsTitle: "Nody Pulse 設定",
        secDevices: "已連線裝置", secShareMac: "分享這台 Mac", secLlm: "本機 LLM 伺服器", secBehavior: "一般",
        noDevicesYet: "尚未新增其他裝置。請在下方貼上從其他裝置複製的連線碼。",
        codeLabel: "連線碼", add: "新增", remove: "刪除",
        chkShareMac: "允許其他裝置監控並切換這台 Mac 模型",
        shareNoteMac: "開啟後會複製連線碼，請貼到其他裝置的設定中。僅限同一區網或 Tailscale 內連線。",
        copyCodeBtn: "複製連線碼", lmToken: "LM Studio 權杖", themeLabel: "外觀", languageLabel: "語言",
        langAuto: "跟隨系統", themeAutoMac: "跟隨 macOS", themeLight: "淺色", themeDark: "深色",
        chkSwap: "切換前先卸載目前模型", chkUpdates: "自動下載新版本",
        settingsFooterMac: "變更會立即生效。擁有連線碼的人可切換這台 Mac 的模型，請勿公開。",
        errBadCode: "連線碼無效，請完整貼上以 nodypulse:// 開頭的連線碼。",
        codeTitle: "連線碼", codeCopiedTitle: "已複製連線碼", shareNotOn: "尚未開啟分享。",
        noNetworkAddr: "找不到網路位址，請檢查網路連線。",
        copiedTailscaleShort: "已複製連線碼。同一個 Tailscale 網路內隨時都能連線。",
        copiedLanShort: "已複製連線碼。僅限同一區網內連線。",
        memWarnTitle: "記憶體可能不足", cancel: "取消", loadAnyway: "仍然載入",
        busyNotice: "請等目前的模型作業完成後再試",
        ollamaMissing: "找不到 Ollama，請確認是否已安裝",
        updateTitle: "更新", updateApplyErr: "無法套用更新，將繼續使用目前版本",
        autostartTitle: "登入啟動"
    )

    static let es = LangText(
        thisMac: "Este Mac", statusLoaded: "Activo", statusLoading: "Cargando", statusIdle: "Inactivo", statusOffline: "Sin conexión",
        noLoadedModel: "Sin modelo cargado", noLlmRunning: "Sin LLM en ejecución", deviceOffline: "Dispositivo desconectado",
        searchingServers: "Buscando Ollama, LM Studio, llama.cpp, vLLM", waitingResponse: "Esperando respuesta",
        startOllama: "Iniciar Ollama", stopOllama: "Detener Ollama", openConnSettings: "Ajustes de conexión",
        pleaseWait: "Espera un momento…", changeModel: "Cambiar modelo", selectModel: "Elegir modelo", unload: "Descargar",
        unloadingModel: "Descargando modelo", memory: "Memoria", unifiedMemory: "Memoria unificada", widgetLabel: "Widget",
        noSwitchableModels: "No hay modelos intercambiables", noInstalledModels: "Sin modelos instalados",
        selectDevice: "Elegir dispositivo", disconnected: "Desconectado", restart: "Reiniciar", download: "Descargar",
        hide: "Ocultar", unpin: "Dejar de fijar", pin: "Siempre visible", expand: "Vista detallada", compact: "Vista compacta",
        settings: "Ajustes", settingsEllipsis: "Ajustes…", close: "Cerrar", hideWidget: "Ocultar widget", showWidget: "Mostrar widget",
        unloadModel: "Descargar modelo", autostartMac: "Abrir al iniciar sesión", copyMacCode: "Copiar código de este Mac",
        checkUpdates: "Buscar actualizaciones", quit: "Salir", settingsTitle: "Ajustes de Nody Pulse",
        secDevices: "Dispositivos", secShareMac: "Compartir este Mac", secLlm: "Servidores LLM locales", secBehavior: "General",
        noDevicesYet: "No hay otros dispositivos. Pega abajo un código copiado de otro dispositivo.",
        codeLabel: "Código de conexión", add: "Añadir", remove: "Eliminar",
        chkShareMac: "Permitir control desde otros dispositivos",
        shareNoteMac: "Actívalo para copiar el código y pégalo en otro dispositivo. Funciona en la misma red local o Tailscale.",
        copyCodeBtn: "Copiar código", lmToken: "Token LM Studio", themeLabel: "Apariencia", languageLabel: "Idioma",
        langAuto: "Según el sistema", themeAutoMac: "Según macOS", themeLight: "Claro", themeDark: "Oscuro",
        chkSwap: "Descargar modelo actual al cambiar", chkUpdates: "Descargar actualizaciones automáticamente",
        settingsFooterMac: "Los cambios se aplican al instante. Quien tenga tu código puede cambiar modelos en este Mac; no lo publiques.",
        errBadCode: "Código no válido. Pega el código completo que empieza por nodypulse://.",
        codeTitle: "Código de conexión", codeCopiedTitle: "Código copiado", shareNotOn: "El uso compartido está desactivado.",
        noNetworkAddr: "No se encontró una dirección de red. Revisa tu conexión.",
        copiedTailscaleShort: "Código copiado. Funciona en cualquier lugar dentro de tu red Tailscale.",
        copiedLanShort: "Código copiado. Solo funciona en la misma red local.",
        memWarnTitle: "Puede faltar memoria", cancel: "Cancelar", loadAnyway: "Cargar igualmente",
        busyNotice: "Espera a que termine la operación actual",
        ollamaMissing: "No se encontró Ollama. Comprueba que esté instalado",
        updateTitle: "Actualizaciones", updateApplyErr: "No se pudo aplicar la actualización; se mantiene la versión actual",
        autostartTitle: "Inicio automático"
    )

    static let de = LangText(
        thisMac: "Dieser Mac", statusLoaded: "Aktiv", statusLoading: "Lädt", statusIdle: "Bereit", statusOffline: "Offline",
        noLoadedModel: "Kein Modell geladen", noLlmRunning: "Kein LLM aktiv", deviceOffline: "Gerät nicht erreichbar",
        searchingServers: "Suche nach Ollama, LM Studio, llama.cpp, vLLM", waitingResponse: "Warte auf Antwort",
        startOllama: "Ollama starten", stopOllama: "Ollama stoppen", openConnSettings: "Verbindungseinstellungen",
        pleaseWait: "Bitte warten…", changeModel: "Modell wechseln", selectModel: "Modell wählen", unload: "Entladen",
        unloadingModel: "Modell wird entladen", memory: "Speicher", unifiedMemory: "Gemeinsamer Speicher", widgetLabel: "Widget",
        noSwitchableModels: "Keine wechselbaren Modelle", noInstalledModels: "Keine Modelle installiert",
        selectDevice: "Gerät wählen", disconnected: "Getrennt", restart: "Neu starten", download: "Laden",
        hide: "Ausblenden", unpin: "Nicht mehr fixieren", pin: "Immer im Vordergrund", expand: "Erweitern", compact: "Kompaktansicht",
        settings: "Einstellungen", settingsEllipsis: "Einstellungen…", close: "Schließen", hideWidget: "Widget ausblenden", showWidget: "Widget einblenden",
        unloadModel: "Modell entladen", autostartMac: "Bei Anmeldung starten", copyMacCode: "Verbindungscode kopieren",
        checkUpdates: "Nach Updates suchen", quit: "Beenden", settingsTitle: "Nody Pulse Einstellungen",
        secDevices: "Verbundene Geräte", secShareMac: "Diesen Mac teilen", secLlm: "Lokale LLM-Server", secBehavior: "Allgemein",
        noDevicesYet: "Keine weiteren Geräte. Füge unten einen kopierten Verbindungscode ein.",
        codeLabel: "Verbindungscode", add: "Hinzufügen", remove: "Entfernen",
        chkShareMac: "Zugriff von anderen Geräten erlauben",
        shareNoteMac: "Beim Aktivieren wird der Code kopiert. Auf dem anderen Gerät einfügen. Nur im lokalen Netz oder Tailscale.",
        copyCodeBtn: "Code kopieren", lmToken: "LM Studio Token", themeLabel: "Design", languageLabel: "Sprache",
        langAuto: "Systemsprache", themeAutoMac: "Wie macOS", themeLight: "Hell", themeDark: "Dunkel",
        chkSwap: "Aktuelles Modell vor Wechsel entladen", chkUpdates: "Updates automatisch herunterladen",
        settingsFooterMac: "Änderungen gelten sofort. Jeder mit dem Code kann Modelle auf diesem Mac wechseln – geheim halten.",
        errBadCode: "Ungültiger Code. Füge den vollständigen nodypulse://-Code ein.",
        codeTitle: "Verbindungscode", codeCopiedTitle: "Code kopiert", shareNotOn: "Freigabe ist nicht aktiviert.",
        noNetworkAddr: "Keine Netzwerkadresse gefunden. Prüfe die Verbindung.",
        copiedTailscaleShort: "Code kopiert. Funktioniert überall im selben Tailscale-Netz.",
        copiedLanShort: "Code kopiert. Funktioniert im selben lokalen Netzwerk.",
        memWarnTitle: "Speicher reicht evtl. nicht", cancel: "Abbrechen", loadAnyway: "Trotzdem laden",
        busyNotice: "Bitte warte, bis der laufende Vorgang endet",
        ollamaMissing: "Ollama nicht gefunden. Prüfe die Installation",
        updateTitle: "Updates", updateApplyErr: "Update konnte nicht installiert werden; aktuelle Version bleibt",
        autostartTitle: "Autostart"
    )

    static let fr = LangText(
        thisMac: "Ce Mac", statusLoaded: "Actif", statusLoading: "Chargement", statusIdle: "Inactif", statusOffline: "Hors ligne",
        noLoadedModel: "Aucun modèle chargé", noLlmRunning: "Aucun LLM actif", deviceOffline: "Appareil inaccessible",
        searchingServers: "Recherche d'Ollama, LM Studio, llama.cpp, vLLM", waitingResponse: "En attente de réponse",
        startOllama: "Démarrer Ollama", stopOllama: "Arrêter Ollama", openConnSettings: "Paramètres de connexion",
        pleaseWait: "Veuillez patienter…", changeModel: "Changer de modèle", selectModel: "Choisir un modèle", unload: "Décharger",
        unloadingModel: "Déchargement…", memory: "Mémoire", unifiedMemory: "Mémoire unifiée", widgetLabel: "Widget",
        noSwitchableModels: "Aucun modèle disponible", noInstalledModels: "Aucun modèle installé",
        selectDevice: "Choisir un appareil", disconnected: "Hors ligne", restart: "Redémarrer", download: "Télécharger",
        hide: "Masquer", unpin: "Détacher", pin: "Toujours visible", expand: "Développer", compact: "Vue compacte",
        settings: "Paramètres", settingsEllipsis: "Paramètres…", close: "Fermer", hideWidget: "Masquer le widget", showWidget: "Afficher le widget",
        unloadModel: "Décharger le modèle", autostartMac: "Ouvrir à la session", copyMacCode: "Copier le code de ce Mac",
        checkUpdates: "Rechercher des mises à jour", quit: "Quitter", settingsTitle: "Paramètres Nody Pulse",
        secDevices: "Appareils connectés", secShareMac: "Partager ce Mac", secLlm: "Serveurs LLM locaux", secBehavior: "Général",
        noDevicesYet: "Aucun autre appareil. Collez ci-dessous un code copié depuis un autre appareil.",
        codeLabel: "Code de connexion", add: "Ajouter", remove: "Supprimer",
        chkShareMac: "Autoriser d'autres appareils à contrôler",
        shareNoteMac: "Activez pour copier le code et collez-le sur un autre appareil. Réseau local ou Tailscale uniquement.",
        copyCodeBtn: "Copier le code", lmToken: "Jeton LM Studio", themeLabel: "Apparence", languageLabel: "Langue",
        langAuto: "Langue du système", themeAutoMac: "Selon macOS", themeLight: "Clair", themeDark: "Sombre",
        chkSwap: "Décharger le modèle avant de changer", chkUpdates: "Télécharger les mises à jour auto",
        settingsFooterMac: "Effet immédiat. Quiconque possède ce code peut changer les modèles de ce Mac : gardez-le privé.",
        errBadCode: "Code invalide. Collez le code complet commençant par nodypulse://.",
        codeTitle: "Code de connexion", codeCopiedTitle: "Code copié", shareNotOn: "Le partage n'est pas activé.",
        noNetworkAddr: "Adresse réseau introuvable. Vérifiez votre connexion.",
        copiedTailscaleShort: "Code copié. Fonctionne partout sur le même réseau Tailscale.",
        copiedLanShort: "Code copié. Uniquement sur le même réseau local.",
        memWarnTitle: "Mémoire insuffisante", cancel: "Annuler", loadAnyway: "Charger quand même",
        busyNotice: "Attendez la fin de l'opération en cours",
        ollamaMissing: "Ollama introuvable. Vérifiez l'installation",
        updateTitle: "Mises à jour", updateApplyErr: "Échec de la mise à jour ; version actuelle conservée",
        autostartTitle: "Démarrage"
    )
}

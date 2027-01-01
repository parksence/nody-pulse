import AppKit
import CryptoKit
import Foundation

enum UpdateState: Equatable {
    case none
    /// 받아서 검증까지 끝났다. 다시 시작하면 적용된다.
    case ready(String)
    /// 앱이 있는 폴더에 쓸 수 없어 사용자가 직접 받아야 한다.
    case manual(String)
}

/// 새 버전을 백그라운드에서 받아 검증해 두고, 앱이 끝날 때 번들을 통째로 바꾼다.
final class Updater {
    private static let asset = "NodyPulse-macOS.zip"

    private struct Staged {
        let tag: String
        let app: URL
        let workDir: URL
    }

    private let current: URL
    private let version: String
    private let base: String
    private let session: URLSession
    private var staged: Staged?

    /// `base`는 테스트에서 이 컴퓨터의 모의 서버로만 바꿀 수 있다.
    init(current: URL, version: String, base: String?) {
        self.current = current
        self.version = version
        self.base = base.flatMap { $0.hasPrefix("http://127.0.0.1:") ? $0 : nil } ?? "https://github.com/parksence/nody-pulse"
        let config = URLSessionConfiguration.ephemeral
        config.httpAdditionalHeaders = ["User-Agent": "nody-pulse"]
        session = URLSession(configuration: config)
    }

    /// 새 버전이 있으면 받아서 검증한다. 이미 최신이면 `.none`이다.
    func check() async throws -> UpdateState {
        let tag = try await latestTag()
        guard Version.isNewer(tag, than: version) else { return .none }
        if staged?.tag == tag { return .ready(tag) }
        // 내려받은 앱을 바로 실행하면 macOS가 읽기 전용 위치로 옮겨 실행해서 바꿀 수 없다.
        guard current.pathExtension == "app", !current.path.contains("/AppTranslocation/"),
              FileManager.default.isWritableFile(atPath: current.deletingLastPathComponent().path)
        else { return .manual(tag) }

        let sums = String(decoding: try await download(tag, "SHA256SUMS.txt"), as: UTF8.self)
        guard let want = Self.expectedSha256(sums, file: Self.asset) else { throw ServerError("체크섬 목록에 앱이 없습니다") }
        let zip = try await download(tag, Self.asset)
        guard SHA256.hash(data: zip).map({ String(format: "%02x", $0) }).joined() == want else {
            throw ServerError("받은 파일이 체크섬과 맞지 않습니다")
        }
        discard()
        staged = try unpack(zip, tag: tag)
        return .ready(tag)
    }

    static func expectedSha256(_ sums: String, file: String) -> String? {
        for line in sums.split(whereSeparator: \.isNewline) {
            let parts = line.split(maxSplits: 1, whereSeparator: \.isWhitespace)
            guard parts.count == 2 else { continue }
            let name = parts[1].trimmingCharacters(in: .whitespaces).drop { $0 == "*" }
            if name == file, parts[0].count == 64, parts[0].allSatisfy(\.isHexDigit) { return parts[0].lowercased() }
        }
        return nil
    }

    private func latestTag() async throws -> String {
        var req = URLRequest(url: URL(string: "\(base)/releases/latest")!)
        req.httpMethod = "HEAD"
        req.timeoutInterval = 10
        guard let (_, resp) = try? await session.data(for: req), let tag = resp.url?.lastPathComponent, Version.parse(tag) != nil
        else { throw ServerError("새 버전을 확인하지 못했습니다. 인터넷 연결을 확인해 주세요") }
        return tag
    }

    private func download(_ tag: String, _ file: String) async throws -> Data {
        let url = URL(string: "\(base)/releases/download/\(tag)/\(file)")!
        guard let (data, resp) = try? await session.data(from: url), (resp as? HTTPURLResponse)?.statusCode == 200
        else { throw ServerError("업데이트를 내려받지 못했습니다") }
        return data
    }

    /// 압축을 풀고 서명, 앱 식별자, 버전이 맞는지 본다.
    private func unpack(_ zip: Data, tag: String) throws -> Staged {
        // 같은 볼륨 안에 풀어야 마지막 교체가 한 번에 끝난다.
        let dir = try FileManager.default.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: current, create: true)
        do {
            let file = dir.appendingPathComponent(Self.asset)
            try zip.write(to: file)
            try Self.run("/usr/bin/ditto", "-x", "-k", file.path, dir.path)
            let app = dir.appendingPathComponent("NodyPulse.app")
            try Self.run("/usr/bin/codesign", "--verify", "--deep", "--strict", app.path)
            let info = NSDictionary(contentsOf: app.appendingPathComponent("Contents/Info.plist"))
            let mine = NSDictionary(contentsOf: current.appendingPathComponent("Contents/Info.plist"))
            guard info?["CFBundleIdentifier"] as? String == mine?["CFBundleIdentifier"] as? String,
                  info?["CFBundleShortVersionString"] as? String == String(tag.drop { $0 == "v" })
            else { throw ServerError("받은 앱의 정보가 릴리스와 맞지 않습니다") }
            return Staged(tag: tag, app: app, workDir: dir)
        } catch {
            try? FileManager.default.removeItem(at: dir)
            throw error
        }
    }

    private static func run(_ tool: String, _ args: String...) throws {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: tool)
        p.arguments = args
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        try p.run()
        p.waitUntilExit()
        guard p.terminationStatus == 0 else { throw ServerError("받은 앱을 검증하지 못했습니다") }
    }

    private func discard() {
        if let staged { try? FileManager.default.removeItem(at: staged.workDir) }
        staged = nil
    }

    /// 받아 둔 앱이 있으면 지금 앱과 바꾼다. 실패하면 지금 앱이 그대로 남는다.
    func install() throws {
        guard let s = staged else { return }
        defer { discard() }
        _ = try FileManager.default.replaceItemAt(current, withItemAt: s.app)
    }

    /// 이 프로세스가 끝나면 앱을 다시 연다.
    func relaunchAfterExit() {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        // 경로는 스크립트에 끼워 넣지 않고 인자로 넘긴다.
        p.arguments = ["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.1; done; exec /usr/bin/open \"$2\"",
                       "sh", String(ProcessInfo.processInfo.processIdentifier), current.path]
        try? p.run()
    }
}

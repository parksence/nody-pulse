import Darwin
import Foundation
import Security

/// 다른 장비에 연결하는 데 필요한 정보와, 그것을 한 줄로 옮기는 연결 코드.
/// 형식: `nodypulse://토큰@주소:포트/이름`
struct Device: Equatable, Hashable, Identifiable {
    static let scheme = "nodypulse://"
    private static let badCode = "연결 코드가 올바르지 않습니다. nodypulse://로 시작하는 코드를 그대로 붙여 넣어 주세요."

    var name: String
    /// `호스트:포트`
    var addr: String
    var token: String
    var id: String { addr }

    static func parse(_ raw: String) -> Result<Device, ServerError> {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix(scheme) else { return .failure(ServerError(badCode)) }
        let rest = String(trimmed.dropFirst(scheme.count))
        let (beforeSlash, rawName): (String, String) = {
            if let i = rest.firstIndex(of: "/") {
                return (String(rest[..<i]), String(rest[rest.index(after: i)...]))
            }
            return (rest, "")
        }()
        let (rawToken, addr): (String, String) = {
            if let i = beforeSlash.firstIndex(of: "@") {
                return (String(beforeSlash[..<i]), String(beforeSlash[beforeSlash.index(after: i)...]))
            }
            return ("", beforeSlash)
        }()
        guard let colon = addr.lastIndex(of: ":") else { return .failure(ServerError(badCode)) }
        let host = String(addr[..<colon])
        let portStr = String(addr[addr.index(after: colon)...])
        let hostOk = !host.isEmpty && host.utf8.allSatisfy { b in
            (0x30...0x39).contains(b) || (0x41...0x5A).contains(b) || (0x61...0x7A).contains(b) ||
            b == 0x2E || b == 0x2D || b == 0x3A || b == 0x5B || b == 0x5D
        }
        guard hostOk, let port = UInt16(portStr), port > 0 else { return .failure(ServerError(badCode)) }
        guard let token = decode(rawToken), token.utf8.allSatisfy({ (0x21...0x7E).contains($0) }) else {
            return .failure(ServerError(badCode))
        }
        guard let decodedName = decode(rawName) else { return .failure(ServerError(badCode)) }
        let filtered = String(decodedName.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) }.prefix(40))
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let name = filtered.isEmpty ? host : filtered
        return .success(Device(name: name, addr: addr, token: token))
    }

    var code: String {
        let prefix = token.isEmpty ? "" : "\(Self.encode(token))@"
        return "\(Self.scheme)\(prefix)\(addr)/\(Self.encode(name))"
    }

    func url(_ path: String) -> String { "http://\(addr)\(path)" }

    /// 코드 목록을 읽는다. 잘못된 줄과 같은 주소의 중복은 건너뛴다.
    static func parseList(_ codes: [String]) -> [Device] {
        var out: [Device] = []
        for raw in codes {
            if case let .success(d) = parse(raw), !out.contains(where: { $0.addr == d.addr }) {
                out.append(d)
            }
        }
        return out
    }

    /// 구분 기호로 쓰이는 ASCII 기호와 공백만 바꾸고, 한글은 읽을 수 있게 둔다.
    private static func encode(_ s: String) -> String {
        var out = ""
        for scalar in s.unicodeScalars {
            let v = scalar.value
            let plain = !scalar.isASCII ||
                (0x30...0x39).contains(v) || (0x41...0x5A).contains(v) || (0x61...0x7A).contains(v) ||
                v == 0x2D || v == 0x5F || v == 0x2E || v == 0x7E
            if plain {
                out.unicodeScalars.append(scalar)
            } else {
                out += String(format: "%%%02X", v)
            }
        }
        return out
    }

    private static func decode(_ s: String) -> String? {
        let bytes = Array(s.utf8)
        var out: [UInt8] = []
        var i = 0
        while i < bytes.count {
            if bytes[i] == 0x25 { // '%'
                guard i + 2 < bytes.count,
                      let hi = hexVal(bytes[i + 1]),
                      let lo = hexVal(bytes[i + 2]) else { return nil }
                out.append((hi << 4) | lo)
                i += 3
            } else {
                out.append(bytes[i])
                i += 1
            }
        }
        return String(bytes: out, encoding: .utf8)
    }

    private static func hexVal(_ b: UInt8) -> UInt8? {
        switch b {
        case 0x30...0x39: return b - 0x30
        case 0x41...0x46: return b - 0x41 + 10
        case 0x61...0x66: return b - 0x61 + 10
        default: return nil
        }
    }
}

enum Reach: Equatable {
    /// Tailscale 주소라 어디서든 연결된다.
    case tailscale
    /// 같은 공유기나 사내망 안에서만 연결된다.
    case localNetwork
}

enum ShareNet {
    static let defaultPort = 19434
    static let minToken = 16

    /// 다른 장비에서 접속할 때 쓸 주소. Tailscale이 있으면 먼저 고른다.
    static func reachableAddress() -> (ip: String, reach: Reach)? {
        if let ip = routeSource("100.100.100.100", port: 53), isTailscale(ip) {
            return (ip, .tailscale)
        }
        if let ip = routeSource("192.0.2.1", port: 9), !ip.hasPrefix("127.") {
            return (ip, .localNetwork)
        }
        return nil
    }

    static func connectionCode(name: String, token: String, port: Int) -> (code: String, reach: Reach)? {
        guard let (ip, reach) = reachableAddress() else { return nil }
        let code = Device(name: name, addr: "\(ip):\(port)", token: token).code
        return (code, reach)
    }

    static func computerName() -> String {
        var buf = [CChar](repeating: 0, count: 256)
        let raw = gethostname(&buf, buf.count - 1) == 0 ? String(cString: buf) : ""
        var name = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if name.hasSuffix(".local") { name.removeLast(6) }
        return name.isEmpty ? "Mac" : name
    }

    /// 운영체제의 암호용 난수로 만든 48자 토큰.
    static func randomToken() -> String? {
        var bytes = [UInt8](repeating: 0, count: 24)
        guard SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess else { return nil }
        return bytes.map { String(format: "%02x", $0) }.joined()
    }

    static func isTailscale(_ ip: String) -> Bool {
        let parts = ip.split(separator: ".").compactMap { Int($0) }
        return parts.count == 4 && parts[0] == 100 && (64..<128).contains(parts[1])
    }

    /// UDP 소켓의 상대만 정한다. 패킷은 나가지 않는다.
    private static func routeSource(_ ip: String, port: UInt16) -> String? {
        let fd = Darwin.socket(AF_INET, SOCK_DGRAM, 0)
        guard fd >= 0 else { return nil }
        defer { Darwin.close(fd) }
        var dst = sockaddr_in()
        dst.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        dst.sin_family = sa_family_t(AF_INET)
        dst.sin_port = port.bigEndian
        guard inet_pton(AF_INET, ip, &dst.sin_addr) == 1 else { return nil }
        let connected = withUnsafePointer(to: &dst) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.connect(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard connected == 0 else { return nil }
        var local = sockaddr_in()
        var len = socklen_t(MemoryLayout<sockaddr_in>.size)
        let got = withUnsafeMutablePointer(to: &local) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.getsockname(fd, $0, &len)
            }
        }
        guard got == 0, local.sin_addr.s_addr != 0 else { return nil }
        var buf = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
        var addr = local.sin_addr
        guard inet_ntop(AF_INET, &addr, &buf, socklen_t(INET_ADDRSTRLEN)) != nil else { return nil }
        return String(cString: buf)
    }
}

struct ShareOptions: Equatable {
    var name: String
    var token: String
    var port: Int
    var ollama: String
    var lmStudio: String
    var lmStudioToken: String
    var llamaCpp: String
    var vllm: String
    var binary: String
}

/// 앱 안에 들어 있는 `nody-pulse-agent`를 띄워 이 Mac을 다른 장비와 공유한다.
/// 앱이 끝나면 stdin이 닫혀 에이전트도 함께 종료된다.
final class ShareServer: @unchecked Sendable {
    private let lock = NSLock()
    private var process: Process?
    private var stdinPipe: Pipe?
    private var current: ShareOptions?

    var isRunning: Bool {
        lock.withLock { process?.isRunning == true }
    }

    var activeOptions: ShareOptions? {
        lock.withLock { process?.isRunning == true ? current : nil }
    }

    /// 설정에 맞춰 에이전트를 켜거나 끄고, 실패하면 이유를 돌려준다.
    func sync(_ want: ShareOptions?) -> String? {
        let same = lock.withLock { () -> Bool in
            guard let want else { return process == nil }
            return process?.isRunning == true && current == want
        }
        if same { return nil }
        stop()
        guard let opts = want else { return nil }
        let binPath = opts.binary.isEmpty ? Self.bundledBinary() : opts.binary
        guard let binPath, FileManager.default.isExecutableFile(atPath: binPath) else {
            return "공유 서버 실행 파일(nody-pulse-agent)을 찾지 못했습니다."
        }
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: binPath)
        proc.arguments = ["--until-stdin-closes"]
        var env = ProcessInfo.processInfo.environment
        env["NODY_PULSE_BIND"] = "0.0.0.0:\(opts.port)"
        env["NODY_PULSE_TOKEN"] = opts.token
        env["NODY_PULSE_NAME"] = opts.name
        env["OLLAMA_URL"] = opts.ollama
        env["LM_STUDIO_URL"] = opts.lmStudio
        env["LM_API_TOKEN"] = opts.lmStudioToken
        env["LLAMA_CPP_URL"] = opts.llamaCpp
        env["VLLM_URL"] = opts.vllm
        proc.environment = env

        let inPipe = Pipe()
        let outPipe = Pipe()
        let errPipe = Pipe()
        proc.standardInput = inPipe
        proc.standardOutput = outPipe
        proc.standardError = errPipe
        do {
            try proc.run()
        } catch {
            return "공유 서버를 실행하지 못했습니다: \(error.localizedDescription)"
        }
        // 포트가 열리면 에이전트가 첫 줄을 바로 출력한다. 실패하면 곧바로 종료된다.
        let first = outPipe.fileHandleForReading.availableData
        if first.isEmpty {
            proc.waitUntilExit()
            let errData = errPipe.fileHandleForReading.readDataToEndOfFile()
            let msg = String(data: errData, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines)
            return (msg?.isEmpty == false) ? msg : "공유 서버를 켜지 못했습니다."
        }
        lock.withLock {
            process = proc
            stdinPipe = inPipe
            current = opts
        }
        return nil
    }

    func stop() {
        let (proc, pipe): (Process?, Pipe?) = lock.withLock {
            let pair = (process, stdinPipe)
            process = nil
            stdinPipe = nil
            current = nil
            return pair
        }
        try? pipe?.fileHandleForWriting.close()
        if let proc, proc.isRunning {
            proc.terminate()
            proc.waitUntilExit()
        }
    }

    private static func bundledBinary() -> String? {
        Bundle.main.executableURL?.deletingLastPathComponent().appendingPathComponent("nody-pulse-agent").path
    }
}

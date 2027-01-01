import Foundation

struct ServerError: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

/// 로컬 LLM 서버와 원격 에이전트를 조회하고 모델을 올리고 내린다.
actor LlmClient {
    private struct Status {
        var installed: [InstalledModel] = []
        var loaded: [LoadedModel] = []
    }

    /// Ollama에 설치된 모델 목록. 거의 바뀌지 않아 1분 동안 다시 묻지 않는다.
    private struct TagCache {
        let base: String
        let at: Date
        let installed: [InstalledModel]
        /// 새로 받아 온 목록에도 없던 실행 중 모델. 이것 때문에 매번 다시 묻지 않는다.
        let unlisted: [String]

        func isFresh(_ base: String, running: [String]) -> Bool {
            self.base == base && Date().timeIntervalSince(at) < 60
                && running.allSatisfy { name in unlisted.contains(name) || installed.contains { $0.name == name } }
        }
    }

    private var tags: TagCache?
    private let quick: URLSession
    private let slow: URLSession
    private var offline: [Provider: (since: Date, failures: Int)] = [:]
    private var remoteOffline: [String: (since: Date, failures: Int)] = [:]
    private let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        return d
    }()

    init() {
        let q = URLSessionConfiguration.ephemeral
        q.timeoutIntervalForRequest = 4
        quick = URLSession(configuration: q)
        let s = URLSessionConfiguration.ephemeral
        s.timeoutIntervalForRequest = 300
        slow = URLSession(configuration: s)
    }

    // MARK: 조회

    /// 꺼져 있는 서버는 3초에서 20초까지 간격을 늘려 가며 확인한다.
    func poll(force: Bool) async -> LlmSnapshot {
        var online: [(Provider, Status)] = []
        for p in Provider.allCases where !Config.base(p).isEmpty {
            if let off = offline[p], !force,
               Date().timeIntervalSince(off.since) < min(20, 1.5 * pow(2, Double(min(off.failures, 4)))) { continue }
            if let status = await read(p, force: force) {
                offline[p] = nil
                online.append((p, status))
            } else {
                offline[p] = (Date(), (offline[p]?.failures ?? 0) + 1)
            }
        }
        guard !online.isEmpty else { return LlmSnapshot() }
        let loaded = online.flatMap(\.1.loaded)
        return LlmSnapshot(
            endpointLabel: online.map(\.0.label).joined(separator: " · "),
            state: loaded.isEmpty ? .idle : .loaded,
            activeModel: loaded.first?.name,
            installed: online.flatMap(\.1.installed),
            loaded: loaded
        )
    }

    private func read(_ p: Provider, force: Bool) async -> Status? {
        let base = Config.base(p)
        switch p {
        case .ollama:
            struct Ps: Decodable {
                struct Model: Decodable { let name: String; let size: UInt64?; let sizeVram: UInt64?; let expiresAt: String? }
                let models: [Model]
            }
            struct Tags: Decodable {
                struct Model: Decodable { let name: String; let size: UInt64? }
                let models: [Model]
            }
            guard let ps: Ps = await get("\(base)/api/ps") else { return nil }
            let running = ps.models.map(\.name)
            if force || tags?.isFresh(base, running: running) != true {
                // 받지 못했으면 다음 조회에서 다시 묻는다.
                let fresh: Tags? = await get("\(base)/api/tags")
                tags = fresh.map { list in
                    let installed = list.models
                        .map { InstalledModel(name: $0.name, sizeBytes: $0.size ?? 0, provider: p) }
                        .sorted { $0.name < $1.name }
                    return TagCache(base: base, at: Date(), installed: installed,
                                    unlisted: running.filter { name in !installed.contains { $0.name == name } })
                }
            }
            return Status(
                installed: tags?.installed ?? [],
                loaded: ps.models.map {
                    LoadedModel(name: $0.name, instanceId: $0.name, provider: p,
                                vramMb: ($0.sizeVram ?? $0.size ?? 0) / 1_048_576, ttlLabel: Self.expiry($0.expiresAt))
                }
            )
        case .lmStudio:
            struct V1: Decodable {
                struct Instance: Decodable { let id: String }
                struct Model: Decodable { let type: String; let key: String; let sizeBytes: UInt64?; let loadedInstances: [Instance]? }
                let models: [Model]
            }
            struct V0: Decodable {
                struct Model: Decodable { let id: String; let state: String? }
                let data: [Model]
            }
            let token = Config.text(Key.lmStudioToken)
            if let v1: V1 = await get("\(base)/api/v1/models", token: token) {
                let llms = v1.models.filter { $0.type == "llm" }
                return Status(
                    installed: llms.map { InstalledModel(name: $0.key, sizeBytes: $0.sizeBytes ?? 0, provider: p) },
                    loaded: llms.flatMap { m in
                        (m.loadedInstances ?? []).map {
                            LoadedModel(name: m.key, instanceId: $0.id, provider: p,
                                        vramMb: (m.sizeBytes ?? 0) / 1_048_576, ttlLabel: "LM Studio")
                        }
                    }
                )
            }
            // 0.4 이전 버전은 상태만 볼 수 있다.
            guard let v0: V0 = await get("\(base)/api/v0/models", token: token) else { return nil }
            return Status(loaded: v0.data.filter { $0.state == "loaded" }.map {
                LoadedModel(name: $0.id, instanceId: $0.id, provider: p, vramMb: 0, ttlLabel: "LM Studio")
            })
        case .llamaCpp, .vllm:
            struct Models: Decodable {
                struct Meta: Decodable { let size: UInt64? }
                struct State: Decodable { let value: String }
                struct Model: Decodable { let id: String; let ownedBy: String?; let meta: Meta?; let status: State? }
                let data: [Model]
            }
            // 8080·8000은 흔한 포트라, 응답한 서버가 정말 그 종류인지 owned_by로 확인한다.
            guard let list: Models = await get("\(base)/v1/models") else { return nil }
            let owner = p == .llamaCpp ? "llamacpp" : "vllm"
            let loaded = list.data.filter { $0.ownedBy == owner && ($0.status?.value ?? "loaded") == "loaded" }.map { m in
                var name = m.id.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? m.id
                if name.hasSuffix(".gguf") { name.removeLast(5) }
                return LoadedModel(name: name, instanceId: m.id, provider: p, vramMb: (m.meta?.size ?? 0) / 1_048_576, ttlLabel: "상시 실행")
            }
            return loaded.isEmpty ? nil : Status(loaded: loaded)
        }
    }

    static func expiry(_ iso: String?) -> String {
        guard let iso, !iso.hasPrefix("0001-") else { return iso == nil ? "" : "계속 유지" }
        guard let t = iso.firstIndex(of: "T") else { return "" }
        return "~" + iso[iso.index(after: t)...].prefix(5)
    }

    enum RemotePoll {
        case skipped
        case ok(RemoteSnapshot)
        case failed(String)
    }

    func remote(_ device: Device, force: Bool) async -> RemotePoll {
        if let off = remoteOffline[device.addr], !force,
           Date().timeIntervalSince(off.since) < min(20, 1.5 * pow(2, Double(min(off.failures, 4)))) {
            return .skipped
        }
        do {
            let data = try await send("GET", device.url("/metrics"), token: device.token, on: quick)
            guard let snap = try? decoder.decode(RemoteSnapshot.self, from: data) else {
                remoteOffline[device.addr] = (Date(), (remoteOffline[device.addr]?.failures ?? 0) + 1)
                return .failed("에이전트 응답을 읽을 수 없습니다. 에이전트를 v0.2 이상으로 올려 주세요")
            }
            remoteOffline[device.addr] = nil
            return .ok(snap)
        } catch {
            remoteOffline[device.addr] = (Date(), (remoteOffline[device.addr]?.failures ?? 0) + 1)
            return .failed(error.localizedDescription)
        }
    }

    func pruneRemotes(keeping addrs: Set<String>) {
        remoteOffline = remoteOffline.filter { addrs.contains($0.key) }
    }

    // MARK: 모델 교체

    func load(_ m: InstalledModel, replacing loaded: [LoadedModel]) async throws {
        let same = loaded.contains { $0.provider == m.provider && $0.name == m.name }
        try await unload(loaded.filter { !($0.provider == m.provider && $0.name == m.name) })
        let base = Config.base(m.provider)
        switch m.provider {
        case .ollama:
            try await post("\(base)/api/generate", ["model": m.name, "prompt": "", "stream": false, "keep_alive": "15m"])
        case .lmStudio:
            // 같은 모델을 다시 요청하면 인스턴스가 하나 더 생긴다.
            if !same { try await post("\(base)/api/v1/models/load", ["model": m.name], token: Config.text(Key.lmStudioToken)) }
        case .llamaCpp, .vllm:
            throw ServerError("\(m.provider.rawValue)는 실행 중에 모델을 바꿀 수 없습니다")
        }
    }

    func unload(_ loaded: [LoadedModel]) async throws {
        for l in loaded {
            let base = Config.base(l.provider)
            switch l.provider {
            case .ollama:
                try await post("\(base)/api/generate", ["model": l.instanceId, "prompt": "", "stream": false, "keep_alive": 0])
            case .lmStudio:
                try await post("\(base)/api/v1/models/unload", ["instance_id": l.instanceId], token: Config.text(Key.lmStudioToken))
            case .llamaCpp, .vllm:
                break
            }
        }
    }

    func remotePost(_ device: Device, _ path: String, _ body: [String: Any]) async throws {
        try await post(device.url(path), body, token: device.token)
    }

    // MARK: HTTP

    private func get<T: Decodable>(_ url: String, token: String = "") async -> T? {
        guard let data = try? await send("GET", url, token: token, on: quick) else { return nil }
        return try? decoder.decode(T.self, from: data)
    }

    private func post(_ url: String, _ body: [String: Any], token: String = "") async throws {
        _ = try await send("POST", url, body: JSONSerialization.data(withJSONObject: body), token: token, on: slow)
    }

    private func send(_ method: String, _ url: String, body: Data? = nil, token: String, on session: URLSession) async throws -> Data {
        guard let u = URL(string: url), u.scheme != nil else { throw ServerError("주소 형식이 잘못됐습니다") }
        var req = URLRequest(url: u)
        req.httpMethod = method
        req.httpBody = body
        if body != nil { req.setValue("application/json", forHTTPHeaderField: "Content-Type") }
        if !token.isEmpty { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        let data: Data, resp: URLResponse
        do {
            (data, resp) = try await session.data(for: req)
        } catch {
            throw ServerError("서버에 연결할 수 없습니다")
        }
        let code = (resp as? HTTPURLResponse)?.statusCode ?? 0
        guard code == 200 else {
            let err = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])?["error"]
            let message = err as? String ?? (err as? [String: Any])?["message"] as? String
            throw ServerError(message ?? "HTTP \(code)")
        }
        return data
    }
}

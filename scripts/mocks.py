"""테스트용 가짜 LLM 서버와 원격 에이전트. 받은 로드/언로드 요청을 순서대로 기록한다.

직접 실행하면 Ollama(21434), LM Studio(21234), llama.cpp(28080), 원격 에이전트(29434)를 함께 띄운다.
"""
import collections
import hashlib
import json
import os
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

GB = 1024**3
AGENT_TOKEN = "smoke-test-token-0123456789"


class Mock:
    """GET 응답은 `routes()`, POST 처리는 `post()`로 정한다."""

    def __init__(self, port):
        self.calls, self.gets = [], collections.Counter()
        mock = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *_):
                pass

            def reply(self, code, obj):
                body = json.dumps(obj).encode()
                self.send_response(code)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                if not mock.allowed(self.headers):
                    return self.reply(401, {"error": "에이전트 토큰이 맞지 않습니다"})
                if self.path == "/_gets":  # 어떤 경로를 몇 번 물었는지
                    return self.reply(200, mock.gets)
                mock.gets[self.path] += 1
                obj = mock.routes().get(self.path)
                self.reply(200 if obj else 404, obj or {"error": "not found"})

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or "{}")
                if not mock.allowed(self.headers):
                    return self.reply(401, {"error": "에이전트 토큰이 맞지 않습니다"})
                self.reply(*mock.post(self.path, body))

        class Server(ThreadingHTTPServer):
            daemon_threads = True

            def handle_error(self, request, client_address):
                # 클라이언트가 Keep-Alive 연결을 끊는 건 정상이라 기록하지 않는다.
                if not isinstance(sys.exc_info()[1], ConnectionError):
                    super().handle_error(request, client_address)

        self.server = Server(("127.0.0.1", port), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def allowed(self, headers):
        return True


class Ollama(Mock):
    models = {
        "broken:70b": 40 * GB,
        "deepseek-r1:8b": int(4.9 * GB),
        "gemma3:12b": int(7.6 * GB),
        "llama3.1:8b": int(4.6 * GB),
        "mistral:7b": int(4.1 * GB),
        "phi4:14b": int(8.4 * GB),
        "qwen2.5-coder:14b": int(8.4 * GB),
        "slow:8b": int(4.7 * GB),
    }

    def __init__(self, port, active=("qwen2.5-coder:14b",)):
        self.active = list(active)
        super().__init__(port)

    def routes(self):
        return {
            "/api/ps": {"models": [
                {"name": n, "size_vram": self.models[n], "expires_at": "2027-01-01T14:45:00Z"} for n in self.active
            ]},
            "/api/tags": {"models": [
                {"name": n, "size": s, "details": {"quantization_level": "Q4_K_M"}} for n, s in self.models.items()
            ]},
        }

    def post(self, path, req):
        name = req["model"]
        if req["keep_alive"] == 0:
            self.calls.append(["unload", name])
            self.active = [n for n in self.active if n != name]
            return 200, {"done": True}
        self.calls.append(["load", name])
        if name.startswith("broken"):
            return 500, {"error": "model requires more system memory (41.2 GiB) than is available"}
        if name.startswith("slow"):
            time.sleep(6)
        self.active.append(name)
        return 200, {"done": True}


class LmStudio(Mock):
    def __init__(self, port):
        self.loaded = []
        super().__init__(port)

    def routes(self):
        def model(key, size):
            inst = [{"id": key, "config": {}}] if key in self.loaded else []
            return {"type": "llm", "key": key, "size_bytes": size, "quantization": {"name": "Q4_K_M"}, "loaded_instances": inst}

        return {"/api/v1/models": {"models": [model("zeta/lm-only-9b", int(5.5 * GB))]}}

    def post(self, path, req):
        if path.endswith("/unload"):
            self.calls.append(["unload", req["instance_id"]])
            self.loaded.remove(req["instance_id"])
        else:
            self.calls.append(["load", req["model"]])
            self.loaded.append(req["model"])
        return 200, {}


class LlamaCpp(Mock):
    def routes(self):
        model = {"id": "../models/Llama-3.1-8B-Q4_K_M.gguf", "owned_by": "llamacpp", "meta": {"size": int(4.6 * GB)}}
        return {"/v1/models": {"object": "list", "data": [model]}}


class Agent(Mock):
    """GPU 두 개에 VRAM이 거의 찬 장비."""

    def allowed(self, headers):
        return headers.get("Authorization") == f"Bearer {AGENT_TOKEN}"

    def routes(self):
        t = int(time.time())
        gpus = [
            {"name": "RTX 4070", "pct": 40 + t % 30, "temp_c": 91, "vram_used_mb": 11200, "vram_total_mb": 12288},
            {"name": "Arc A380", "pct": 5 + t % 10, "temp_c": None, "vram_used_mb": 300, "vram_total_mb": 6144},
        ]
        loaded = {"name": "gemma3:12b", "instance_id": "gemma3:12b", "provider": "Ollama", "vram_mb": 7782, "ttl_label": "~14:45"}
        installed = [
            {"name": "gemma3:12b", "size_bytes": int(7.6 * GB), "quant": "Q4_K_M", "provider": "Ollama"},
            {"name": "qwen3:32b", "size_bytes": int(20 * GB), "quant": "Q4_K_M", "provider": "Ollama"},
        ]
        snap = {
            "name": "GPU Server", "online": True,
            "hw": {
                "cpu_pct": 10 + t % 20, "cpu_sub": "16 cores", "ram_pct": 44, "ram_used_mb": 28672, "ram_total_mb": 65536,
                "gpu_pct": gpus[0]["pct"], "gpu_temp_c": 91, "vram_used_mb": 11200, "vram_total_mb": 12288,
                "gpu_backend": "RTX 4070", "gpus": gpus,
            },
            "llm": {
                "provider": "OLLAMA", "endpoint_label": "LOCAL LLM · OLLAMA", "state": "Loaded", "active_model": "gemma3:12b",
                "vram_used_mb": 7782, "vram_total_mb": 12288, "ttl_label": "~14:45", "installed": installed, "loaded": [loaded],
            },
            "bridge_title": "원격 에이전트", "bridge_status": "연결됨", "bridge_left": "GPU Server", "bridge_right": "v0.2.0",
        }
        return {"/metrics": snap}

    def post(self, path, req):
        self.calls.append([path, req.get("model")])
        return 200, {"ok": True}


class Releases:
    """GitHub 릴리스 페이지 흉내. 최신 태그로 넘겨 주고 파일과 체크섬을 내려 준다."""

    def __init__(self, port, files, tag="v0.0.1"):
        self.tag, self.files, self.corrupt, self.downloads = tag, files, False, []
        mock = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_HEAD(self):
                self.do_GET()

            def do_GET(self):
                base = f"http://127.0.0.1:{port}"
                name = self.path.rsplit("/", 1)[-1]
                if self.path == "/releases/latest":
                    self.send_response(302)
                    self.send_header("Location", f"{base}/releases/tag/{mock.tag}")
                    self.send_header("Content-Length", "0")
                    return self.end_headers()
                if self.path.startswith("/releases/tag/"):
                    body = b"release page"
                elif name == "SHA256SUMS.txt":
                    body = "".join(f"{hashlib.sha256(d).hexdigest()}  {n}\n" for n, d in mock.files.items()).encode()
                elif name in mock.files:
                    mock.downloads.append(self.path)
                    body = mock.files[name] + (b"!" if mock.corrupt else b"")
                else:
                    return self.send_error(404)
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                if self.command == "GET":
                    self.wfile.write(body)

        self.server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
        self.server.daemon_threads = True
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


if __name__ == "__main__":
    Ollama(21434)
    LmStudio(21234)
    LlamaCpp(28080)
    Agent(29434)
    for path in sys.argv[1:]:
        with open(path, "rb") as f:
            files = {os.path.basename(path): f.read()}
        Releases(39500, files, "v9.9.9")
        Releases(39501, files, "v9.9.9").corrupt = True
    threading.Event().wait()

"""스모크 테스트용 가짜 Ollama. 로드/언로드 상태만 흉내 내고 호출 순서를 기록한다."""
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MODELS = {"gemma3:12b": 8149190253, "llama3.1:8b": 4920753328, "qwen2.5-coder:14b": 8988124069}
state = {"active": "qwen2.5-coder:14b", "calls": []}


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def reply(self, obj):
        body = json.dumps(obj).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/api/ps":
            name = state["active"]
            loaded = [{"name": name, "size_vram": MODELS[name], "expires_at": "2027-01-01T14:45:00Z"}] if name else []
            self.reply({"models": loaded})
        elif self.path == "/api/tags":
            self.reply({"models": [
                {"name": n, "size": s, "details": {"quantization_level": "Q4_K_M"}} for n, s in MODELS.items()
            ]})
        else:
            self.reply(state)

    def do_POST(self):
        req = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if req["keep_alive"] == 0:
            state["calls"].append(["unload", req["model"]])
            state["active"] = None
        else:
            state["calls"].append(["load", req["model"]])
            state["active"] = req["model"]
        self.reply({"done": True})


class Server(ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        # 클라이언트가 Keep-Alive 연결을 끊는 건 정상이라 기록하지 않는다.
        if not isinstance(sys.exc_info()[1], ConnectionError):
            super().handle_error(request, client_address)


def serve(port):
    return Server(("127.0.0.1", port), Handler)


if __name__ == "__main__":
    serve(int(sys.argv[1]) if len(sys.argv) > 1 else 11434).serve_forever()

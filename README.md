# Nody Pulse

로컬 LLM이 켜져 있는지, PC 자원을 얼마나 쓰는지 바탕화면에서 바로 보는 작은 위젯입니다.
WebView(Chromium) 없이 Windows와 macOS의 네이티브 API로만 그립니다.

<p>
  <img src="docs/windows.png" width="356" alt="Windows 상세 화면">
  <img src="docs/windows-menu.png" width="356" alt="설치된 모델 변경 목록">
</p>

CI의 Windows 환경(GPU 없음)에서 잰 값은 실행 파일 813KB, 작업 집합 약 29MB, 띄워 둔 채 20초 동안 CPU 31ms입니다.
제작 과정은 [블로그 글](https://blog.hjparkk.com/posts/nody-pulse-native-local-llm-monitor-widget/)에 정리했습니다.

## 기능

| | Windows 10/11 | macOS |
|---|---|---|
| 화면 | Rust + Win32 + Direct2D | Swift + AppKit + SwiftUI |
| CPU·RAM | `GetSystemTimes` · `GlobalMemoryStatusEx` | `host_statistics` · `host_statistics64` |
| GPU·VRAM·온도 | NVIDIA만 (`nvml.dll` 직접 호출) | 미지원 |
| Ollama 상태·모델 교체·언로드 | O | O |
| LM Studio 상태 | O (보기만, 모델 교체는 미지원) | 미지원 |
| 원격 노드 보기 | O (`nody-pulse-agent` 필요) | 미지원 |

- 설치된 모델을 목록에서 고르면 지금 올라간 모델을 먼저 내리고(`keep_alive: 0`) 새 모델을 올립니다.
- Windows 위젯은 표시 값이 바뀔 때만 다시 그리고, 화면을 잠그면 수집을 멈춥니다.
- LLM 포트가 닫혀 있으면 조회 간격을 최대 20초까지 늘립니다.

## 실행

### Windows

1. [Releases](https://github.com/parksence/nody-pulse/releases)에서 `nody-pulse.exe`를 받아 실행합니다. 설치 과정은 없습니다.
2. 처음 실행하면 같은 폴더에 `nody-pulse.toml`이 생깁니다. Ollama 주소나 원격 에이전트 주소를 여기서 바꾸고 다시 실행합니다.
3. `Win + Shift + L` 또는 트레이 아이콘으로 숨기고 다시 띄웁니다.

서명하지 않은 실행 파일이라 SmartScreen 경고가 뜰 수 있습니다.

### macOS

```bash
./macos/build-macos.sh
open dist/NodyPulse.app
```

Releases의 `NodyPulse-macOS.zip`은 Apple Silicon용이며 Apple 공증을 받지 않아 Gatekeeper가 막을 수 있습니다. 직접 빌드하는 방법을 권합니다.

### 원격 에이전트 (선택)

다른 장비의 상태를 Windows 위젯에서 함께 보고 모델을 바꿀 때 씁니다.

```bash
cargo build --release -p nody-pulse-agent
NODY_PULSE_BIND=<Tailscale IP>:19434 ./target/release/nody-pulse-agent
```

기본값은 `127.0.0.1:19434`라 밖에서 접속할 수 없습니다. **에이전트에는 인증이 없으므로** `0.0.0.0` 대신 Tailscale 같은 사설망 주소에만 여세요.
에이전트의 CPU 값은 1분 load average를 코어 수로 나눈 근삿값이고, macOS에서만 메모리를 읽습니다.

## 구조

- `crates/core`: 설정, Ollama·LM Studio 클라이언트, 백오프
- `crates/win-widget`: Windows 위젯 (`nody-pulse.exe`)
- `crates/agent`: 원격 노드용 HTTP 에이전트 (`nody-pulse-agent`)
- `macos`: macOS 메뉴바·플로팅 위젯 (`NodyPulse.app`)
- `scripts`: 가짜 Ollama와 Windows 스모크 테스트. CI가 실제 창을 띄워 클릭하고 캡처합니다.

## 알려진 제한

- Windows 위젯은 DPI 배율을 직접 처리하지 않아 125% 이상 배율에서 글자가 조금 흐릴 수 있습니다.

## 라이선스

MIT

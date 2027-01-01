# Nody Pulse

로컬 LLM이 켜져 있는지, PC 자원을 얼마나 쓰는지 바탕화면에서 바로 보는 작은 위젯입니다.
WebView(Chromium) 없이 Windows와 macOS의 네이티브 API로만 그립니다.

<p>
  <img src="docs/windows.png" width="270" alt="Windows 상세 화면">
  <img src="docs/windows-menu.png" width="270" alt="설치된 모델 변경 목록">
  <img src="docs/macos.png" width="270" alt="macOS 화면">
</p>

CI의 Windows 환경(GPU 없음)에서 잰 값은 실행 파일 약 1.2MB, 메모리 약 26MB, 띄워 둔 채 20초 동안 CPU 31ms입니다.
제작 과정은 [블로그 글](https://blog.hjparkk.com/posts/nody-pulse-native-local-llm-monitor-widget/)에 정리했습니다.

## 기능

| | Windows 10/11 | macOS 13+ (Apple Silicon) |
|---|---|---|
| CPU·RAM과 최근 5분 그래프 | O | O |
| GPU 사용률·VRAM | NVIDIA·AMD·Intel, 여러 개면 눌러서 전환 | 이 Mac은 미지원, 원격 장비는 O |
| GPU 온도 | NVIDIA만 | 이 Mac은 미지원, 원격 장비는 O |
| Ollama·LM Studio 모델 교체 | O | O |
| llama.cpp·vLLM 상태 보기 | O | O |
| 올리기 전 메모리 부족 경고 | O (VRAM) | O (통합 메모리) |
| GPU 온도·VRAM 알림 | O | 미지원 |
| 원격 장비 보기와 모델 교체 | O | O |
| 로그인할 때 자동 실행, 위치 기억, 설정 창, 새 버전 안내 | O | O |

- 모델을 고르면 지금 올라간 모델을 먼저 내리고 새 모델을 올립니다. 실패하면 서버가 알려 준 이유를 보여 줍니다.
- LM Studio 모델 교체에는 0.4 이상이 필요합니다. 그보다 낮으면 상태만 보입니다.
- llama.cpp와 vLLM은 서버를 켤 때 모델이 정해지므로 위젯에서 바꾸지 않습니다.
- 메모리 부족 경고는 모델 파일 크기로 어림한 값입니다. 문맥 길이에 따라 실제 사용량은 달라집니다.
- 꺼져 있는 LLM 서버는 조회 간격을 최대 20초까지 늘리고, Windows 위젯은 화면을 잠그면 수집을 멈춥니다.

## 실행

### Windows

1. [Releases](https://github.com/parksence/nody-pulse/releases/latest)에서 `nody-pulse.exe`를 받아 실행합니다. 설치 과정은 없습니다.
2. `Win + Shift + L` 또는 트레이 아이콘으로 숨기고 다시 띄웁니다. 트레이 아이콘 색은 LLM 상태를 나타냅니다.
3. 트레이 아이콘을 오른쪽 클릭하면 모델 변경, 자동 실행, 설정이 있습니다.

설정은 실행 파일과 같은 폴더의 `nody-pulse.toml`에 저장되고, 파일을 직접 고쳐도 바로 반영됩니다.

### macOS

```bash
./macos/build-macos.sh
open dist/NodyPulse.app
```

메뉴 막대 아이콘을 클릭하면 위젯을 숨기거나 띄우고, 오른쪽 클릭하면 메뉴가 열립니다.
Releases의 `NodyPulse-macOS.zip`은 Apple 공증을 받지 않아 Gatekeeper가 막을 수 있습니다. 직접 빌드하는 방법을 권합니다.

### 내려받은 파일 확인

실행 파일에 코드 서명이 없어 Windows SmartScreen 경고가 뜰 수 있습니다. 대신 GitHub Actions가 이 저장소의 코드로 빌드했다는 증명과 체크섬을 함께 올립니다.

```bash
gh attestation verify nody-pulse.exe -R parksence/nody-pulse
```

`SHA256SUMS.txt`의 값과 비교해도 됩니다. Windows에서는 `Get-FileHash nody-pulse.exe`로 구합니다.

### 원격 에이전트 (선택)

다른 장비의 상태를 위젯에서 함께 보고 모델을 바꿀 때 씁니다. Windows용 `nody-pulse-agent.exe`와 Apple Silicon용 파일은 Releases에 있고, Linux는 직접 빌드합니다.

```bash
cargo build --release -p nody-pulse-agent
export NODY_PULSE_TOKEN=$(openssl rand -hex 24)
echo "$NODY_PULSE_TOKEN"   # 위젯 설정의 '원격 에이전트 토큰'에 같은 값을 넣는다
NODY_PULSE_BIND=<Tailscale IP>:19434 ./target/release/nody-pulse-agent
```

Windows PC에서는 PowerShell로 실행합니다.

```powershell
$env:NODY_PULSE_TOKEN = "<16자 이상의 임의 문자열>"
$env:NODY_PULSE_BIND = "<Tailscale IP>:19434"
.\nody-pulse-agent.exe
```

- 기본 주소는 `127.0.0.1:19434`라 밖에서 접속할 수 없습니다. 다른 주소로 열려면 16자 이상의 토큰이 꼭 있어야 하고, 없으면 실행되지 않습니다.
- 통신은 암호화되지 않은 HTTP입니다. 인터넷에 직접 열지 말고 Tailscale 같은 사설망에서만 쓰세요.
- 그 밖의 환경 변수: `NODY_PULSE_NAME`, `OLLAMA_URL`, `LM_STUDIO_URL`, `LM_API_TOKEN`, `LLAMA_CPP_URL`, `VLLM_URL`

v0.1의 에이전트는 토큰을 지원하지 않습니다. 위젯과 에이전트를 함께 v0.2로 올려 주세요.

## 외부로 나가는 통신

하루에 한 번 GitHub 릴리스 페이지에서 최신 버전 번호만 확인합니다. 사용 정보는 보내지 않으며, 설정에서 끌 수 있습니다.
그 밖에는 설정에 적힌 LLM 서버와 에이전트 주소에만 접속합니다. 토큰은 설정 파일(Windows)과 UserDefaults(macOS)에 암호화하지 않고 저장합니다.

## 구조

- `crates/core`: 설정, LLM 서버 클라이언트, 그래프 기록, 알림 판단
- `crates/telemetry`: 운영체제별 CPU·RAM·GPU 측정
- `crates/win-widget`: Windows 위젯 (`nody-pulse.exe`)
- `crates/agent`: 원격 장비용 HTTP 에이전트 (`nody-pulse-agent`)
- `macos`: macOS 위젯 (`NodyPulse.app`)
- `scripts`: 모의 LLM 서버와 Windows 스모크 테스트

CI는 Windows에서 실제 창을 띄워 클릭하고 캡처하며, macOS에서는 앱의 상태 관리와 화면을 모의 서버에 붙여 확인합니다.

## 알려진 제한

- CI에 GPU가 없어 GPU 값은 실제 장비에서 자동으로 검증하지 못합니다. AMD·Intel은 Windows 성능 카운터를 읽으며, 온도는 나오지 않습니다.
- 에이전트는 Linux에서 NVIDIA GPU만 읽습니다.

## 라이선스

MIT

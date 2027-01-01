# Nody Pulse

CPU·메모리·GPU 사용량을 바탕화면에서 바로 보고, 로컬 LLM 모델을 한 번에 바꾸는 작은 위젯입니다.
WebView(Chromium) 없이 Windows와 macOS의 네이티브 API로만 그립니다.

<p>
  <img src="docs/windows.png" width="270" alt="Windows 위젯">
  <img src="docs/windows-menu.png" width="270" alt="다크 모드 모델 선택 목록">
  <img src="docs/macos.png" width="270" alt="macOS 위젯">
</p>

<img src="docs/windows-settings.png" width="600" alt="Windows 설정 창">

CI의 Windows 환경(GPU 없음)에서 잰 값은 실행 파일 약 1.4MB, 전용 메모리(Private) 약 13MB, 띄워 둔 채 20초 동안 CPU 31~47ms입니다.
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
| 메모리 정리 | O | 미지원 (macOS는 일반 앱에 허용하지 않음) |
| GPU 온도·VRAM 알림 | O | 미지원 |
| 여러 장비 함께 보기와 모델 교체 | O (Windows·macOS·Linux 조합 자유) | O (Windows·macOS·Linux 조합 자유) |
| 설정에서 이 장비 공유 켜기 (연결 코드 복사) | O (내장) | O (앱 번들에 포함) |
| 밝은·어두운 모드(시스템 자동 맞춤) | O | O |
| 다국어 지원 (8개 언어, 시스템 언어 자동 맞춤) | O | O |
| 앱 안에서 자동 업데이트 (체크섬 검증 후 재시작) | O | O |
| 로그인할 때 자동 실행, 위치 기억, 설정 창 | O | O |

- 모델을 고르면 지금 올라간 모델을 먼저 내리고 새 모델을 올립니다. 실패하면 서버가 알려 준 이유를 보여 줍니다.
- LM Studio 모델 교체에는 0.4 이상이 필요합니다. 그보다 낮으면 상태만 보입니다.
- llama.cpp와 vLLM은 서버를 켤 때 모델이 정해지므로 위젯에서 바꾸지 않습니다.
- 메모리 부족 경고는 모델 파일 크기로 어림한 값입니다. 문맥 길이에 따라 실제 사용량은 달라집니다.
- 모델 이름은 위젯 맨 아래 한 줄에만 작게 나오고, 누르면 목록이 펼쳐집니다.
- 메모리 정리는 다른 프로그램이 당장 쓰지 않는 메모리를 비웁니다. 프로그램을 끄거나 데이터를 지우지 않으며, 지금 쓰는 창과 LLM 서버는 건너뜁니다. 비운 프로그램을 다시 쓰면 그만큼 메모리가 다시 늘어납니다.
- 꺼져 있는 LLM 서버와 오프라인 장비는 조회 간격을 최대 20초까지 늘리고, Windows 위젯은 화면을 잠그면 수집을 멈춥니다.
- 등록한 장비가 2~3대면 위젯 상단에 탭이 나란히 뜨고, 4대 이상이면 장비 선택 시트로 전환합니다.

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

### 자동 업데이트

새 버전이 나오면 백그라운드에서 실행 파일과 `SHA256SUMS.txt`를 받아 체크섬을 검증해 둡니다. 위젯 상단에 안내 배너가 뜨면 다시 시작 버튼 한 번으로 교체됩니다. 쓰기 권한이 없는 폴더에 있다면 수동 다운로드 링크를 안내합니다.

### 내려받은 파일 확인

실행 파일에 코드 서명이 없어 Windows SmartScreen 경고가 뜰 수 있습니다. 대신 GitHub Actions가 이 저장소의 코드로 빌드했다는 증명과 체크섬을 함께 올립니다.

```bash
gh attestation verify nody-pulse.exe -R parksence/nody-pulse
```

`SHA256SUMS.txt`의 값과 비교해도 됩니다. Windows에서는 `Get-FileHash nody-pulse.exe`로 구합니다.

## 여러 장비 함께 보기 (선택 사항)

컴퓨터를 한 대만 쓴다면 건너뛰어도 됩니다. 등록한 장비가 없으면 위젯에 아무것도 표시되지 않습니다.

Mac-Mac, Windows-Windows, Windows-Mac, Linux 서버 등 조합과 대수에 제한 없이 한 위젯에서 보고 모델을 바꿀 수 있습니다.

### 위젯이 켜져 있는 Windows·macOS 장비 연결

별도 에이전트를 띄울 필요 없이 앱 안에서 바로 공유할 수 있습니다.

1. 보여 줄 장비의 위젯에서 설정을 열고, '함께 볼 장비'에서 '이 컴퓨터를 다른 장비에서 보기'를 켭니다.
2. 자동으로 복사된 연결 코드(`nodypulse://토큰@주소:포트/이름`)를 볼 장비의 설정 창 '함께 볼 장비'에 붙여 넣고 추가합니다.

Tailscale이 켜져 있으면 Tailscale 주소를 우선으로 만들고, 아니면 같은 공유기(사설망) 주소를 사용합니다.

### 화면 없는 Linux 서버 등 (독립 에이전트)

위젯을 띄울 수 없는 서버에서는 `nody-pulse-agent`에 `--share`만 붙여 실행합니다. 48자 토큰을 자동으로 만들어 저장하고 연결 코드를 바로 출력합니다.

```bash
cargo build --release -p nody-pulse-agent
./target/release/nody-pulse-agent --share
```

출력된 `nodypulse://...` 연결 코드를 위젯 설정에 붙여 넣으면 바로 등록됩니다.

- 공유 서버는 사설망(공유기 내부, Tailscale 등)에서 들어온 연결만 받으며, 브라우저 `Origin` 헤더가 붙은 요청은 차단합니다.
- 외부 주소로 열려면 16자 이상의 토큰이 반드시 필요하고, 통신 자체는 HTTP이므로 인터넷에 직접 열지 말고 사설망 안에서만 쓰세요.
- v0.2의 단일 원격 설정(`remote_agent_url` 등)은 실행 시 새 장비 목록 형식으로 자동 변환됩니다.
- 그 밖의 환경 변수: `NODY_PULSE_BIND`, `NODY_PULSE_TOKEN`, `NODY_PULSE_NAME`, `OLLAMA_URL`, `LM_STUDIO_URL`, `LM_API_TOKEN`, `LLAMA_CPP_URL`, `VLLM_URL`

## 외부로 나가는 통신

주기적으로 GitHub 릴리스 페이지에서 최신 버전 번호를 확인하고, 새 버전이 있으면 릴리스 파일과 체크섬을 내려받습니다. 사용 정보는 보내지 않으며, 설정에서 자동 업데이트를 끌 수 있습니다.
그 밖에는 설정에 적힌 LLM 서버와 등록한 장비 주소에만 접속합니다. 연결 코드와 토큰은 설정 파일(Windows)과 UserDefaults(macOS)에 평문으로 저장됩니다.

## 구조

- `crates/core`: 설정, 연결 코드, LLM 서버 클라이언트, 그래프 기록, 알림 판단, 업데이트 검증
- `crates/telemetry`: 운영체제별 CPU·RAM·GPU 측정
- `crates/agent`: 원격 장비 공유용 HTTP 서버 라이브러리 및 CLI (`nody-pulse-agent`)
- `crates/win-widget`: Windows 위젯 (`nody-pulse.exe`, 공유 서버 내장)
- `macos`: macOS 위젯 (`NodyPulse.app`, 공유 서버 번들 포함)
- `scripts`: 모의 LLM 서버와 Windows 스모크 테스트
- `docs/REGRESSIONS.md`: 고친 문제와 자동 검사 목록. `python3 scripts/check_regressions.py`로 확인

CI는 Windows에서 실제 창을 띄워 클릭·업데이트·공유 서버까지 확인하고 캡처하며, macOS에서는 앱의 상태 관리·공유 서버·업데이트·화면을 모의 서버에 붙여 확인합니다.

## 알려진 제한

- CI에 GPU가 없어 GPU 값은 실제 장비에서 자동으로 검증하지 못합니다. AMD·Intel은 Windows 성능 카운터를 읽으며, 온도는 나오지 않습니다.
- 에이전트는 Linux에서 NVIDIA GPU만 읽습니다.

## 라이선스

MIT

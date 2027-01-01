# Nody Pulse

WebView(Chromium) 없이 순수 OS 네이티브 API만으로 구현한 초경량 **Windows 11 · macOS 로컬 LLM 및 시스템 모니터링 위젯**입니다.

## 주요 특징
- **No WebView (브라우저 엔진 0개)**:
  - **Windows**: 순수 Rust + Win32 + Direct2D + DirectWrite + DWM Acrylic 네이티브 단일 `.exe`
  - **macOS**: 순수 Swift + AppKit + SwiftUI (`NSVisualEffectView`) + Mach 커널 직접 호출 네이티브 `.app`
- **외부 프로세스 생성 0회**:
  - Windows에서는 `nvidia-smi.exe` 대신 `nvml.dll` C API를 동적 바인딩하고, CPU·RAM은 `GetSystemTimes`·`GlobalMemoryStatusEx`를 직접 호출합니다.
  - macOS에서는 `host_statistics64`·`task_info` Mach API로 직접 수집합니다.
- **유휴 CPU 최소화**:
  - 60fps 렌더링 루프 대신 표시 값이 바뀔 때만 1프레임 다시 그리는 이벤트 기반 리페인트(Dirty-flag)와 화면 잠금(`WTS_SESSION_LOCK`) 시 폴링 일시정지를 적용했습니다.
  - 트레이 최소화 시 `EmptyWorkingSet`으로 미사용 메모리 페이지를 즉시 반환합니다.
- **로컬 LLM 모니터링 & 설치된 모델 원클릭 교체**:
  - Ollama(`:11434`)와 LM Studio(`:1234`)의 현재 로드된 모델·VRAM·잔여 상태와 설치된 모델 목록(`/api/tags`)을 자동 감지합니다.
  - 위젯 내 `모델 변경 ▾` 드롭다운 또는 작업표시줄 트레이 메뉴에서 기존 모델을 자동 언로드(`keep_alive: 0`)한 뒤 새 모델을 VRAM에 예열 로드할 수 있습니다.
- **원격 노드(Windows ↔ Mac mini) 통합**:
  - 초경량 Rust 데몬 `nody-pulse-agent`를 Mac mini 등 원격 장비에 띄우고 `nody-pulse.toml`에 Tailscale 사설 주소를 입력하면 한 위젯에서 두 장비의 상태와 모델을 동시에 제어할 수 있습니다.

## 빠른 실행

### Windows
1. GitHub Releases 또는 Actions 아티팩트에서 `nody-pulse.exe`를 내려받아 실행합니다(설치 불필요).
2. 실행 파일과 같은 폴더에 자동 생성되는 `nody-pulse.toml`에서 Ollama 주소나 원격 에이전트 주소를 조정할 수 있습니다.
3. 어디서든 `Win + Shift + L`로 위젯을 0.02초 만에 토글할 수 있습니다.

### macOS
```bash
./macos/build-macos.sh
open dist/NodyPulse.app
```

### 원격 에이전트 (선택, Mac mini ↔ Windows 연동)
```bash
cargo build --release -p nody-pulse-agent
NODY_PULSE_BIND=0.0.0.0:19434 ./target/release/nody-pulse-agent
```

## 프로젝트 구조
- `crates/core`: 공통 설정(`nody-pulse.toml`), Ollama/LM Studio Keep-Alive 클라이언트, 지수 백오프
- `crates/win-widget`: Windows 11 네이티브 Direct2D/NVML/트레이 위젯 (`nody-pulse.exe`)
- `crates/agent`: 원격 노드 상태·모델 교체용 초경량 Rust HTTP 데몬 (`nody-pulse-agent`)
- `macos`: macOS 네이티브 메뉴바·플로팅 유리 위젯 (`NodyPulse.app`)

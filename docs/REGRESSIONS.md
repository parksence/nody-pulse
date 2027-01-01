# 회귀 등록부

한 번 고친 문제가 다시 나오지 않게, 겪은 문제마다 원인과 자동 검사를 함께 적어 둡니다.
`scripts/check_regressions.py`가 CI에서 이 문서를 읽어, 항목이 빠졌거나 적힌 검사가 코드에서 사라졌으면 빌드를 막습니다.

새 문제를 고칠 때는 검사를 먼저 만들고, 아래 형식으로 다음 번호를 추가합니다.
자동 검사 줄에는 파일과 그 안에 있는 시험 이름(또는 문구)을 차례로 적습니다.

## REG-001 스크롤 직후 클릭하면 엉뚱한 모델을 고름

- 증상: 목록을 휠로 넘긴 직후 누르면 스크롤하기 전 그 자리에 있던 모델이 선택됨
- 원인 (Root Cause): 클릭 영역은 마지막으로 그린 화면의 것인데, 입력이 다시 그리기보다 먼저 처리됨
- 수정 (Fix): 클릭을 처리하기 전에 `UpdateWindow`로 밀린 그리기를 끝낸 뒤 `hit_test`를 부름
- 자동 검사 (Guard): `scripts/smoke_windows.py` → `스크롤한 목록에서 교체`
- 자동 검사 (Guard): `scripts/smoke_windows.py` → `연달아 입력해도 스크롤한 모델 요청`

## REG-002 설정 창이 위젯 뒤로 숨음

- 증상: 설정 창을 열어 두면 몇 초 뒤 항상 위에 있는 위젯이 덮음
- 원인 (Root Cause): 위젯 크기를 맞출 때마다 창 순서까지 맨 앞으로 바꿈
- 수정 (Fix): `resize_widget`에 `SWP_NOZORDER`를 주고 설정 창도 `WS_EX_TOPMOST`로 만듦
- 자동 검사 (Guard): `scripts/smoke_windows.py` → `위젯이 설정 창을 덮었다`

## REG-003 종료할 때 비정상 종료 코드

- 증상: 위젯을 끄면 프로세스가 접근 위반으로 끝나거나 트레이 아이콘이 남음
- 원인 (Root Cause): Direct2D 객체와 트레이 아이콘을 창이 사라진 뒤 스레드 로컬 소멸자가 정리함
- 수정 (Fix): 창이 살아 있는 `WM_DESTROY` 안에서 상태를 꺼내(`take`) 트레이 아이콘까지 지움
- 자동 검사 (Guard): `scripts/smoke_windows.py` → `비정상 종료 코드`
- 자동 검사 (Guard): `scripts/check_regressions.py` → `check_teardown`

## REG-004 일괄 바꾸기로 문구가 망가짐

- 증상: '숨기기'의 '기기'까지 '장비'로 바뀌어 없는 낱말이 화면에 나옴
- 원인 (Root Cause): 낱말 경계를 보지 않고 파일 전체에서 찾아 바꿈
- 수정 (Fix): 문구를 되돌리고, 8개 언어의 모든 문구를 훑는 시험을 둠
- 자동 검사 (Guard): `crates/core/src/i18n.rs` → `no_text_is_empty_or_corrupted`
- 자동 검사 (Guard): `scripts/check_regressions.py` → `check_forbidden`

## REG-005 긴 언어에서 글자가 겹치거나 잘림

- 증상: 독일어 메모리 칸의 이름과 정리 버튼이 맞닿고, 설정 화면의 긴 이름이 잘림
- 원인 (Root Cause): 한국어 길이에 맞춘 고정 너비를 다른 언어에서 재어 보지 않음
- 수정 (Fix): 버튼 너비를 글꼴로 재서 정하고, 이름이 함께 들어가지 않으면 RAM으로 줄임. 설명은 잰 높이만큼 칸을 늘림
- 자동 검사 (Guard): `crates/win-widget/src/renderer.rs` → `memory_label_never_touches_the_clean_pill`
- 자동 검사 (Guard): `crates/win-widget/src/renderer.rs` → `widget_labels_fit_in_every_language`
- 자동 검사 (Guard): `crates/win-widget/src/settings_scene.rs` → `labels_are_not_cut_off_in_any_language`
- 자동 검사 (Guard): `crates/win-widget/src/settings_scene.rs` → `everything_fits_in_the_window_without_overlap`

## REG-006 설정 창 아래가 텅 비고 오른쪽 끝이 어긋남

- 증상: 창의 아래쪽 절반 가까이가 비고, 줄마다 컨트롤의 오른쪽 끝이 2~6px씩 다름
- 원인 (Root Cause): 가장 긴 화면에 맞춰 창 높이를 정했고, 컨트롤마다 여백을 따로 적음
- 수정 (Fix): 창을 680×496으로 줄이고 모든 컨트롤을 `R - IN`에 맞춤
- 자동 검사 (Guard): `crates/win-widget/src/settings_scene.rs` → `window_has_no_dead_space_at_the_bottom`
- 자동 검사 (Guard): `crates/win-widget/src/settings_scene.rs` → `right_controls_share_one_edge`

## REG-007 간단히 보기의 모델 줄이 아래 테두리에 붙음

- 증상: 간단히 보기에서 모델 이름이 창 아래쪽에 닿을 듯 붙어 보임
- 원인 (Root Cause): 모델 줄 높이를 글자 높이에 맞춰 여백이 7px뿐이었음
- 수정 (Fix): 모델 줄을 38px로 늘리고 그 아래에 여백을 더 둠
- 자동 검사 (Guard): `crates/win-widget/src/renderer.rs` → `compact_model_line_keeps_a_bottom_margin`

## REG-008 창 상태를 빌린 채 Win32를 불러 다시 빌림

- 증상: 창을 옮기거나 메뉴를 띄울 때 `RefCell`을 두 번 빌려 멈추거나 입력이 무시됨
- 원인 (Root Cause): `SetWindowPos`처럼 메시지를 바로 보내는 함수를 `with_app`·`with` 안에서 불러 `wnd_proc`에 다시 들어옴
- 수정 (Fix): 필요한 값만 꺼내고, 그런 함수는 빌림이 끝난 뒤에 부름
- 자동 검사 (Guard): `scripts/check_regressions.py` → `check_reentrancy`

## REG-009 macOS CPU 측정 오차와 쓸데없는 깨어남

- 증상: CPU가 가끔 0%로 나와 시험이 실패하고, 등록한 장비가 없어도 2초마다 깨어나 화면을 다시 그림
- 원인 (Root Cause): 커널 CPU 값은 최대 1초 늦게 바뀌는데 바로 다시 읽음. 원격 조회 반복문이 늘 돌았고, 화면에 쓰지 않는 메모리 값을 `@Published`로 바꿈
- 수정 (Fix): 값이 바뀔 때까지 기다려 재고, 원격 조회는 장비가 있을 때만 돌리며, 숨긴 동안에는 화면 상태를 바꾸지 않음
- 자동 검사 (Guard): `crates/telemetry/src/lib.rs` → `samples_this_machine`
- 자동 검사 (Guard): `macos/Tests/main.swift` → `장비가 없으면 원격 조회 중지(REG-009)`
- 자동 검사 (Guard): `macos/Tests/main.swift` → `숨긴 동안 다시 그리지 않음(REG-009)`

## REG-010 공개 파일에 개인 경로가 남거나 굵은 글씨가 깨짐

- 증상: 사용자 폴더 경로나 토큰이 저장소에 올라가거나, 문서에 별표 두 개가 글자 그대로 보임
- 원인 (Root Cause): 로컬에서 만든 내용을 그대로 붙여 넣음. 굵은 글씨를 닫는 별표 바로 뒤에 조사가 오면 마크다운이 닫는 표시로 읽지 못하는 경우가 있음
- 수정 (Fix): 개인 정보를 지우고, 조사가 붙는 자리에는 굵은 글씨를 쓰지 않음
- 자동 검사 (Guard): `scripts/check_regressions.py` → `check_forbidden`
- 자동 검사 (Guard): `scripts/check_regressions.py` → `check_markdown`

## REG-011 한국어 설명이 낱말 중간에서 줄이 바뀜

- 증상: "넣으세요."가 "넣으세"와 "요."로 나뉘어 마지막 줄에 한 글자만 남음
- 원인 (Root Cause): DirectWrite는 한글을 음절마다 끊을 수 있다고 봄. 줄바꿈 방식을 `EMERGENCY_BREAK`로 바꿔도 같음
- 수정 (Fix): 한국어 안내는 글꼴로 너비를 재서 띄어쓰기 자리에서 줄을 바꾸고, 한 낱말이 칸보다 길 때만 나눔
- 자동 검사 (Guard): `crates/win-widget/src/draw.rs` → `lines_break_only_at_spaces`
- 자동 검사 (Guard): `crates/win-widget/src/settings_scene.rs` → `notes_wrap_between_words`

## REG-012 어두운 모드에서 입력칸 안내 글자가 보이지 않음

- 증상: 연결 코드 칸의 "연결 코드 붙여 넣기"가 어두운 바탕에 묻힘
- 원인 (Root Cause): `EM_SETCUEBANNER`는 화면 모드와 상관없이 시스템 회색으로 글자를 그림
- 수정 (Fix): 칸이 비어 있으면 `WM_PAINT` 뒤에 `Palette`의 `dim` 색으로 다시 그림
- 자동 검사 (Guard): `scripts/smoke_windows.py` → `입력칸 안내 글자가 흐리다`
- 자동 검사 (Guard): `crates/win-widget/src/draw.rs` → `dim on fill`

## REG-013 언어를 바꿔도 예전 언어 안내가 남음

- 증상: 독일어로 바꾼 설정 창에 한국어 복사 안내가 그대로 보임
- 원인 (Root Cause): 안내와 오류를 이미 번역된 글자로 들고 있는데 언어를 바꿀 때 지우지 않음
- 수정 (Fix): 언어가 바뀌면 띄워 둔 안내와 오류를 지움
- 자동 검사 (Guard): `crates/win-widget/src/settings.rs` → `language_change_clears_old_messages`
- 자동 검사 (Guard): `scripts/smoke_windows.py` → `언어를 바꿨는데 예전 언어 안내가 남았다`
- 자동 검사 (Guard): `macos/Tests/main.swift` → `언어를 바꾸면 예전 언어 안내가 사라짐(REG-013)`

## REG-014 공유가 꺼져 있는데 복사했다는 안내가 보임

- 증상: macOS 설정에서 공유 스위치는 꺼져 있는데 "연결 코드를 복사했습니다"가 나옴
- 원인 (Root Cause): 안내를 공유 상태와 따로 그림. 에이전트가 없으면 공유 시험을 조용히 건너뛰어 드러나지 않음
- 수정 (Fix): 공유가 켜져 있을 때만 안내를 그리고, 에이전트가 없으면 시험을 실패로 끝냄
- 자동 검사 (Guard): `macos/Tests/main.swift` → `공유가 꺼져 있으면 복사 안내를 숨김(REG-014)`

## REG-015 README의 그림이 깨짐

- 증상: README가 가리키는 설정 창 그림이 저장소에 없어 빈칸으로 보임
- 원인 (Root Cause): 그림을 추가하지 않고 문서만 고침
- 수정 (Fix): 그림을 넣고, 문서가 가리키는 파일이 있는지 확인함
- 자동 검사 (Guard): `scripts/check_regressions.py` → `check_images`

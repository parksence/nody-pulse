"""실제 Windows 세션에서 위젯을 띄워 클릭하고, 기능이 동작하는지와 죽지 않는지를 확인한다.

사용법: python scripts/smoke_windows.py <exe가 있는 폴더> <캡처를 둘 폴더>
"""
import ctypes
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
import urllib.error
import urllib.request
import winreg
from ctypes import wintypes

from PIL import ImageGrab

import mocks

user32 = ctypes.windll.user32
for name in ("FindWindowW", "GetDlgItem", "GetWindow"):
    getattr(user32, name).restype = wintypes.HWND
user32.GetDlgItem.argtypes = [wintypes.HWND, ctypes.c_int]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, ctypes.c_void_p]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
user32.SetWindowPos.argtypes = [wintypes.HWND, wintypes.HWND] + [ctypes.c_int] * 4 + [wintypes.UINT]
user32.GetWindow.argtypes = [wintypes.HWND, wintypes.UINT]
user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
user32.IsWindowVisible.argtypes = [wintypes.HWND]
user32.SetProcessDpiAwarenessContext.argtypes = [ctypes.c_void_p]
user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))

WM_SETTEXT, WM_COMMAND, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_EXITSIZEMOVE = 0x0C, 0x111, 0x201, 0x20A, 0x232
TOGGLE_VIS, AUTOSTART, SETTINGS, CHECK_UPDATE, QUIT = 2001, 2008, 2009, 2011, 2099
IDYES, IDNO = 6, 7
HEADER = 46
W, H, TABS, BANNER = 368, 240, 46, 54
MINI = (296, 146)
SHEET = HEADER + 10 + 52 + 6 + 6  # 머리말, 여백, 목록 제목, 목록 위아래 여백
ROW = 42
FOOT = 48  # 내리기 버튼 줄

bin_dir, out = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
home = pathlib.Path(tempfile.mkdtemp())  # 설정 파일이 exe 옆에 생기므로 빈 폴더에서 실행한다.
exe = shutil.copy(bin_dir / "nody-pulse.exe", home)
config = home / "nody-pulse.toml"
subprocess.run(["powershell", "-NoProfile", "-Command", "(New-Object -ComObject Shell.Application).MinimizeAll()"])

ollama = mocks.Ollama(11434)
agent_ollama = mocks.Ollama(21434, active=[])
fake_agent = mocks.Agent(29434)
old_exe = pathlib.Path(exe).read_bytes()
new_exe = old_exe + b"new build"  # 뒤에 덧붙인 바이트는 실행에 영향을 주지 않는다.
releases = mocks.Releases(39500, {"nody-pulse.exe": new_exe})
proc = hwnd = None


def wait(what, cond, timeout=12):
    end = time.time() + timeout
    while time.time() < end:
        if proc and proc.poll() is not None:
            sys.exit(f"FAIL: 위젯이 종료됨 (exit {proc.returncode:#x}) - {what}")
        if cond():
            print("ok:", what, flush=True)
            return
        time.sleep(0.05)
    shot("fail")
    sys.exit(f"FAIL: 시간 초과 - {what}")


def start():
    global proc, hwnd
    proc = subprocess.Popen([exe], env=dict(os.environ, NODY_PULSE_UPDATE_BASE="http://127.0.0.1:39500"))
    wait("창 생성", lambda: user32.FindWindowW("NodyPulseNativeWidget", None))
    hwnd = user32.FindWindowW("NodyPulseNativeWidget", None)
    wait("창 표시", lambda: user32.IsWindowVisible(hwnd))


def rect(h=None):
    r = wintypes.RECT()
    user32.GetWindowRect(h or hwnd, ctypes.byref(r))
    return r.left, r.top, r.right, r.bottom


def size():
    l, t, r, b = rect()
    return r - l, b - t


def click(x, y, pause=0.25):
    user32.PostMessageW(hwnd, WM_LBUTTONDOWN, 1, (int(y) << 16) | int(x))
    time.sleep(pause)


def command(cmd, h=None):
    user32.PostMessageW(h or hwnd, WM_COMMAND, cmd, 0)


def wheel_down(n, pause=0.3):
    for _ in range(n):
        user32.PostMessageW(hwnd, WM_MOUSEWHEEL, (0x10000 - 120) << 16, 0)
    time.sleep(pause)


def shot(name, h=None):
    time.sleep(0.4)
    ImageGrab.grab(rect(h)).save(out / f"{name}.png")


def open_menu(pause=0.25):
    """맨 아래 모델 줄을 누른다."""
    click(100, size()[1] - 37, pause)


def sheet_height(rows=5, foot=True):
    return SHEET + ROW * rows + (FOOT if foot else 0)


def row(i, rows=5, foot=True, base=H):
    """목록은 창 아래쪽에 붙고, 창은 목록 높이만큼 늘어난다."""
    return 100, max(sheet_height(rows, foot), base) - 6 - (FOOT if foot else 0) - ROW * rows + ROW * i + ROW // 2


def header_button(i):
    """오른쪽부터 숨기기, 항상 위, 간단히 보기, 설정."""
    click(size()[0] - 24 - 32 * i, HEADER // 2)


def edit_config(**values):
    raw = config.read_text("utf-8")
    lines = [l for l in raw.splitlines() if l.split("=")[0].strip() not in values]
    config.write_text("\n".join(lines + [f"{k} = {v}" for k, v in values.items()]) + "\n", "utf-8")


def autostart():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run") as k:
            return winreg.QueryValueEx(k, "NodyPulse")[0]
    except FileNotFoundError:
        return None


def finish():
    command(QUIT)
    proc.wait(10)
    assert proc.returncode == 0, f"비정상 종료 코드 {proc.returncode:#x}"
    print("ok: 정상 종료", flush=True)


# --- 띄워 둔 채 쓰는 자원 ---
def cpu_ms():
    t = [wintypes.FILETIME() for _ in range(4)]
    handle = wintypes.HANDLE(int(proc._handle))
    assert ctypes.windll.kernel32.GetProcessTimes(handle, *map(ctypes.byref, t)), "GetProcessTimes 실패"
    return sum((f.dwHighDateTime << 32 | f.dwLowDateTime) for f in t[2:]) / 1e4


class MemoryCounters(ctypes.Structure):
    """PROCESS_MEMORY_COUNTERS_EX"""
    _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in (
        "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage",
        "QuotaPeakNonPagedPoolUsage", "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage", "PrivateUsage")]


def memory_text():
    m = MemoryCounters(cb=ctypes.sizeof(MemoryCounters))
    handle = wintypes.HANDLE(int(proc._handle))
    assert ctypes.windll.kernel32.K32GetProcessMemoryInfo(handle, ctypes.byref(m), m.cb), "GetProcessMemoryInfo 실패"
    return f"Working Set {m.WorkingSetSize / 2**20:.1f} MB, Private {m.PrivateUsage / 2**20:.1f} MB"


# CI 가상 머신이 띄워 둔 시스템 안내 창이 반투명한 위젯 뒤로 비치지 않게 닫는다.
while popup := user32.FindWindowW("#32770", "System Properties"):
    user32.SendMessageW(popup, 0x0010, 0, 0)
    time.sleep(0.2)

# --- 모델 목록, 스크롤, 교체 ---
start()
wait("기본 크기", lambda: size() == (W, H))
wait("기본 설정 파일 생성", lambda: config.exists() and "ollama_url" in config.read_text("utf-8"))
time.sleep(4)
print(f"시작 직후 메모리: {memory_text()}", flush=True)
shot("0-en-auto")  # 영어 Windows CI에서 auto가 영어로 뜨는지 확인한다.
edit_config(language='"ko"')
time.sleep(5)  # 그래프가 그려질 만큼 기록을 쌓는다.
shot("1-loaded")
open_menu()
wait("목록만큼 창이 늘어남", lambda: size() == (W, sheet_height()))
shot("2-menu")
wheel_down(20)
shot("3-menu-scrolled")
click(*row(2))  # 8개 중 끝의 5개가 보이므로 셋째 줄은 phi4:14b
wait("스크롤한 목록에서 교체", lambda: ollama.calls == [["unload", "qwen2.5-coder:14b"], ["load", "phi4:14b"]])
wait("목록을 닫으면 원래 크기", lambda: size() == (W, H))
time.sleep(1)

# --- 메모리 정리: 메모리 칸 오른쪽 위 버튼 ---
click(213, HEADER + 19)
time.sleep(2.5)
shot("3-memory-cleaned")

# --- 실패 이유 안내 ---
open_menu()
click(*row(0))
wait("실패하는 모델 요청", lambda: ["load", "broken:70b"] in ollama.calls)
shot("4-load-failed")

# --- 로드가 6초 걸리는 동안에도 다른 일이 멈추지 않는지: 설정 파일을 고쳐 배율을 바꾼다 ---
# 화면을 다시 그릴 틈 없이 입력이 몰려도 스크롤한 뒤의 목록에서 골라야 한다.
time.sleep(1)
target = row(4, foot=False)  # 앞의 실패로 올라간 모델이 없어 내리기 줄이 없다.
open_menu(pause=0)
wheel_down(20, pause=0)
click(*target)
wait("연달아 입력해도 스크롤한 모델 요청", lambda: ["load", "slow:8b"] in ollama.calls)
edit_config(ui_scale=1.5)
wait("로드 중 설정 반영(배율 1.5)", lambda: size() == (W * 1.5, H * 1.5), timeout=4)
r = rect()
assert r[2] <= user32.GetSystemMetrics(0) and r[3] <= user32.GetSystemMetrics(1), f"커진 창이 화면을 벗어남 {r}"
assert "slow:8b" not in ollama.active, "로드가 이미 끝나 검증이 되지 않음"
shot("5-scale-150")
edit_config(ui_scale=0)
wait("배율 복귀", lambda: size() == (W, H))
wait("오래 걸리는 모델 로드 완료", lambda: ollama.active == ["slow:8b"])

# --- 미니 모드, 숨기기, 자동 실행 ---
header_button(2)
wait("미니 모드", lambda: size() == MINI)
shot("6-mini")
header_button(2)
wait("상세 모드 복귀", lambda: size() == (W, H))
command(TOGGLE_VIS)
wait("숨기기", lambda: not user32.IsWindowVisible(hwnd))
command(TOGGLE_VIS)
wait("다시 보이기", lambda: user32.IsWindowVisible(hwnd))
command(AUTOSTART)
wait("자동 실행 등록", lambda: autostart() == f'"{exe}"')
command(AUTOSTART)
wait("자동 실행 해제", lambda: autostart() is None)

# --- 위치 기억 ---
user32.SetWindowPos(hwnd, None, 140, 90, 0, 0, 0x0001 | 0x0004)
user32.PostMessageW(hwnd, WM_EXITSIZEMOVE, 0, 0)
wait("위치 저장", lambda: (home / "nody-pulse.state.toml").exists())
finish()
start()
wait("재실행 후 위치 복원", lambda: rect()[:2] == (140, 90))

# --- LM Studio와 llama.cpp를 함께 인식하고 서버를 넘나들며 교체 ---
lm, llama = mocks.LmStudio(1234), mocks.LlamaCpp(8080)
ollama.calls.clear()
command(TOGGLE_VIS)
time.sleep(0.5)
command(TOGGLE_VIS)  # 다시 보일 때 꺼져 있던 서버도 바로 확인한다.
time.sleep(3)
open_menu()
wheel_down(20)
shot("7-three-servers")
click(*row(4))  # LM Studio 모델은 목록 끝에 있다.
wait("LM Studio 모델로 교체", lambda: lm.calls == [["load", "zeta/lm-only-9b"]])
assert ollama.calls == [["unload", "slow:8b"]], ollama.calls

# --- 설정 창에서 원격 장비 연결 (실제 에이전트 실행 파일) ---
env = dict(os.environ, OLLAMA_URL="http://127.0.0.1:21434", LM_STUDIO_URL="", LLAMA_CPP_URL="", VLLM_URL="")
bad = subprocess.run([bin_dir / "nody-pulse-agent.exe"], env=dict(env, NODY_PULSE_BIND="0.0.0.0:39434"), capture_output=True, timeout=10)
assert bad.returncode == 2, "토큰 없이 외부 주소를 열면 안 된다"
env.update(NODY_PULSE_BIND="127.0.0.1:39434", NODY_PULSE_TOKEN=mocks.AGENT_TOKEN)
agent = subprocess.Popen([bin_dir / "nody-pulse-agent.exe"], env=env)

command(SETTINGS)
wait("설정 창", lambda: user32.FindWindowW("NodyPulseSettings", None))
dlg = user32.FindWindowW("NodyPulseSettings", None)
time.sleep(0.5)

NAV, BACK, SWAP, ADDRESSES, THEME, SIZE, ALERTS, TEMP_UP = 10, 20, 30, 31, 40, 50, 70, 72
SHARE, COPY, OLLAMA_FIELD, CODE, ADD, REMOVE = 80, 81, 100, 150, 310, 400
code_test_pc = f"nodypulse://{mocks.AGENT_TOKEN}@127.0.0.1:39434/Test%20PC"
code_gpu = f"nodypulse://{mocks.AGENT_TOKEN}@127.0.0.1:29434/GPU%20Server"
code_offline = f"nodypulse://{mocks.AGENT_TOKEN}@127.0.0.1:29439/Offline%20Mac"


def saved(key):
    return tomllib.loads(config.read_text("utf-8")).get(key)


def contrast(a, b):
    def lum(c):
        return sum(k * (v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4)
                   for k, v in zip((0.2126, 0.7152, 0.0722), (x / 255 for x in c)))
    a, b = sorted((lum(a), lum(b)), reverse=True)
    return (a + 0.05) / (b + 0.05)


def hint_contrast():
    """연결 코드 칸에서 바탕과 가장 뚜렷하게 다른 점의 명도 대비. 글자 획의 가장 진한 곳이다."""
    time.sleep(0.4)
    colors = ImageGrab.grab(rect(user32.GetDlgItem(dlg, CODE))).convert("RGB").getcolors(1 << 20)
    back = max(colors)[1]
    return max(contrast(c, back) for _, c in colors)


def has_callout(color):
    """설정 창의 오른쪽 영역에 파란 안내 상자가 있는지. 왼쪽 메뉴도 같은 색을 쓴다."""
    time.sleep(0.4)
    l, t, r, b = rect(dlg)
    colors = ImageGrab.grab((l + 200, t, r, b)).convert("RGB").getcolors(1 << 20)
    return any(n > 1000 and c == color for n, c in colors)


def title(h):
    buf = ctypes.create_unicode_buffer(128)
    user32.GetWindowTextW(h, buf, 128)
    return buf.value


def press(cid):
    """버튼이 나타나기를 기다렸다가 실제 클릭과 같은 신호(BM_CLICK)를 보낸다."""
    wait(f"설정 버튼 {cid}", lambda: user32.GetDlgItem(dlg, cid))
    user32.PostMessageW(user32.GetDlgItem(dlg, cid), 0x00F5, 0, 0)
    time.sleep(0.3)


def type_in(cid, text):
    user32.SendMessageW(user32.GetDlgItem(dlg, cid), WM_SETTEXT, 0, ctypes.c_wchar_p(text))


shot("8-settings-models", dlg)


def above(a, b):
    """창 a가 b보다 앞에 있는지."""
    while b := user32.GetWindow(b, 3):  # GW_HWNDPREV
        if b == a:
            return True
    return False


before = cpu_ms()
time.sleep(5)  # 위젯이 몇 번 갱신될 시간
print(f"설정 창을 연 채 5초간 CPU 시간: {cpu_ms() - before:.0f} ms, {memory_text()}", flush=True)
assert above(dlg, hwnd), "위젯이 설정 창을 덮었다"
press(SWAP)
wait("스위치가 바로 저장됨", lambda: saved("auto_swap_unload") is False)
press(SWAP)
press(ADDRESSES)
type_in(OLLAMA_FIELD, "localhost:11434")
user32.SendMessageW(dlg, WM_COMMAND, 0x0200 << 16 | OLLAMA_FIELD, None)  # 입력칸을 벗어남
shot("8-settings-addresses", dlg)
assert saved("ollama_url") == "http://127.0.0.1:11434", "잘못된 주소를 저장했다"
type_in(OLLAMA_FIELD, "http://127.0.0.1:11434/")
press(BACK)
press(NAV + 1)
press(SIZE + 3)
wait("크기 150%가 바로 반영됨", lambda: size() == (W * 1.5, H * 1.5))
shot("8-settings-general", dlg)
press(SIZE)
wait("크기 자동", lambda: size() == (W, H))
press(THEME + 2)
time.sleep(0.5)
shot("8-settings-general-dark", dlg)
press(THEME)
press(NAV + 2)
press(TEMP_UP)
wait("알림 기준 변경", lambda: saved("gpu_temp_alert_c") == 90)
shot("8-settings-alerts", dlg)
press(ALERTS)
wait("알림 끄기", lambda: saved("alerts") is False and not user32.GetDlgItem(dlg, TEMP_UP))
press(ALERTS)

press(NAV + 3)
type_in(CODE, "127.0.0.1:39434")
press(ADD)
assert not saved("devices"), "잘못된 연결 코드를 저장했다"
shot("8-settings-devices-error", dlg)
type_in(CODE, code_test_pc)
press(ADD)
wait("장비 등록", lambda: saved("devices") == [code_test_pc])
press(SHARE)
wait("공유를 켜면 복사 버튼이 나옴", lambda: user32.GetDlgItem(dlg, COPY))
shot("8-settings-devices", dlg)
assert has_callout((0xEB, 0xF3, 0xFF)), "복사 안내가 보이지 않는다"
light = hint_contrast()
# 설정 창은 주기적으로 깨어나지 않으므로, 밖에서 바꾼 설정이 신호만으로 반영되는지 본다.
edit_config(language='"de"', theme='"dark"')
wait("열린 설정 창에 언어 변경 반영", lambda: "Einstellungen" in title(dlg))
shot("8-settings-devices-de-dark", dlg)
assert not has_callout((0x17, 0x2B, 0x4D)), "언어를 바꿨는데 예전 언어 안내가 남았다"
dark = hint_contrast()
print(f"입력칸 안내 글자 대비: 밝게 {light:.1f}, 어둡게 {dark:.1f}", flush=True)
assert min(light, dark) >= 4, "입력칸 안내 글자가 흐리다"
type_in(CODE, "n")
shot("8-settings-devices-typed", dlg)
type_in(CODE, "")
assert hint_contrast() >= 4, "칸을 비웠는데 안내 글자가 돌아오지 않았다"
edit_config(language='"ko"', theme='"auto"')
wait("언어 복귀", lambda: "설정" in title(dlg))
press(SHARE)
press(REMOVE)
wait("장비 삭제", lambda: saved("devices") == [])
wait("탭 사라짐", lambda: size() == (W, H))
type_in(CODE, code_test_pc)
press(ADD)
command(2, dlg)
wait("설정 창 닫기", lambda: not user32.FindWindowW("NodyPulseSettings", None))
print(f"설정 창을 닫은 뒤 메모리: {memory_text()}", flush=True)
assert saved("ui_scale") == 0 and saved("auto_swap_unload") is True
wait("원격 탭 표시", lambda: size() == (W, H + TABS))
click(265, HEADER + 18)
time.sleep(3)
shot("9-remote-agent")
open_menu()
click(*row(1, foot=False))
wait("원격 장비의 모델 로드", lambda: agent_ollama.calls == [["load", "deepseek-r1:8b"]])

# --- 장비 4대(목록 시트 전환), GPU 두 개, VRAM 부족 확인 ---
edit_config(devices=f'["{code_test_pc}", "{code_gpu}", "{code_offline}"]')
time.sleep(4)
click(180, HEADER + 18)  # 4대 이상이면 탭 대신 장비 선택 막대가 뜬다.
shot("10-device-sheet")
click(*row(2, rows=4, foot=False))  # 0: 이 PC, 1: Test PC, 2: GPU Server, 3: Offline Mac
time.sleep(8)
shot("11-multi-gpu")
click(300, HEADER + TABS + 50)
shot("12-second-gpu")
WARN = "VRAM이 부족할 수 있습니다"
for answer, expected in ((IDNO, []), (IDYES, [["/llm/load", "qwen3:32b"]])):
    open_menu()
    click(*row(1, rows=2, base=H + TABS))
    wait("VRAM 부족 경고", lambda: user32.FindWindowW("#32770", WARN))
    if answer == IDNO:
        shot("13-vram-warning", user32.FindWindowW("#32770", WARN))
    command(answer, user32.FindWindowW("#32770", WARN))
    time.sleep(1)
    assert fake_agent.calls == expected, fake_agent.calls
print("ok: 경고에서 아니요는 취소, 예는 진행", flush=True)

# --- 이 PC 공유(내장 에이전트) 켜기·인증·끄기 ---
edit_config(share="true", share_port=39435)
wait("공유 토큰 자동 생성", lambda: len(tomllib.loads(config.read_text("utf-8")).get("share_token", "")) >= 16)
share_token = tomllib.loads(config.read_text("utf-8"))["share_token"]


def fetch_share(token):
    req = urllib.request.Request("http://127.0.0.1:39435/metrics", headers={"Authorization": f"Bearer {token}"})
    try:
        with urllib.request.urlopen(req, timeout=2) as resp:
            return resp.status, resp.read().decode("utf-8")
    except urllib.error.HTTPError as e:
        return e.code, ""
    except OSError:
        return 0, ""


wait("내장 공유 서버 응답", lambda: fetch_share(share_token)[0] == 200)
assert fetch_share("wrong-token")[0] == 401, "틀린 토큰을 막아야 한다"
print("ok: 내장 공유 서버 인증 확인", flush=True)


edit_config(devices="[]", share="false")
wait("원격 해제", lambda: size() == (W, H))
wait("공유 서버 종료", lambda: fetch_share(share_token)[0] == 0)
before = cpu_ms()
time.sleep(20)
print(f"20초간 CPU 시간: {cpu_ms() - before:.0f} ms, {memory_text()}", flush=True)
shot("14-final")
agent.kill()

# --- 화면 모드 및 다국어 ---
edit_config(language='"ja"')
time.sleep(2)
shot("15-ja")
edit_config(language='"de"')
time.sleep(2)
shot("15-de")
edit_config(language='"ko"', theme='"dark"')
time.sleep(3)
shot("15-dark")
open_menu()
shot("16-dark-menu")
click(100, HEADER + 5)  # 시트 바깥
edit_config(theme='"light"')

# --- 업데이트: 깨진 파일은 거절하고, 온전한 파일은 받아서 다시 시작하면 바뀐다 ---
pending = home / "nody-pulse.exe.new"
releases.tag, releases.corrupt = "v9.9.9", True
command(CHECK_UPDATE)
wait("업데이트 내려받기", lambda: releases.downloads)
time.sleep(2)
assert not pending.exists() and size() == (W, H), "체크섬이 다른 파일을 받아들였다"
releases.corrupt = False
command(CHECK_UPDATE)
wait("업데이트 안내", lambda: size() == (W, H + BANNER))
assert pending.read_bytes() == new_exe
shot("17-update-ready")
first = proc
click(W - 50, HEADER + 22)
first.wait(10)
assert first.returncode == 0, f"비정상 종료 코드 {first.returncode:#x}"
proc = None
wait("새 버전으로 다시 실행", lambda: user32.FindWindowW("NodyPulseNativeWidget", None))
hwnd = user32.FindWindowW("NodyPulseNativeWidget", None)
assert pathlib.Path(exe).read_bytes() == new_exe, "실행 파일이 바뀌지 않았다"
wait("이전 파일 정리", lambda: not (home / "nody-pulse.exe.old").exists())
time.sleep(2)
shot("18-updated")

# 그냥 종료해도 받아 둔 버전이 적용된다.
releases.files["nody-pulse.exe"] = old_exe
command(CHECK_UPDATE)
wait("두 번째 업데이트 안내", lambda: size() == (W, H + BANNER))
command(QUIT)
wait("종료하면서 교체", lambda: pathlib.Path(exe).read_bytes() == old_exe)
time.sleep(1)
assert not user32.FindWindowW("NodyPulseNativeWidget", None), "종료했는데 다시 실행됐다"
print("PASS")

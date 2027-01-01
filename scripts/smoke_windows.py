"""실제 Windows 세션에서 위젯을 띄워 클릭하고, 죽지 않는지와 모델 교체 순서를 확인한다.

사용법: python scripts/smoke_windows.py target/release/nody-pulse.exe out_dir
"""
import ctypes
import pathlib
import subprocess
import sys
import threading
import time
from ctypes import wintypes

from PIL import ImageGrab

import mock_ollama

user32 = ctypes.windll.user32
user32.FindWindowW.restype = wintypes.HWND
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
WM_COMMAND, WM_LBUTTONDOWN = 0x0111, 0x0201
CMD_TOGGLE_VIS, CMD_QUIT = 2001, 2099

exe, out = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
threading.Thread(target=mock_ollama.serve(11434).serve_forever, daemon=True).start()
# 반투명 위젯 뒤로 다른 창이 비치지 않게 바탕화면만 남긴다.
subprocess.run(["powershell", "-NoProfile", "-Command", "(New-Object -ComObject Shell.Application).MinimizeAll()"])
time.sleep(1)
proc = subprocess.Popen([str(exe)])


def wait(what, cond, timeout=15):
    end = time.time() + timeout
    while time.time() < end:
        if proc.poll() is not None:
            sys.exit(f"FAIL: 위젯이 종료됨 (exit {proc.returncode:#x}) - {what}")
        if cond():
            print("ok:", what)
            return
        time.sleep(0.1)
    sys.exit(f"FAIL: 시간 초과 - {what}")


def size():
    r = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    return r.right - r.left, r.bottom - r.top


def click(x, y):
    user32.PostMessageW(hwnd, WM_LBUTTONDOWN, 1, (y << 16) | x)


def command(cmd):
    user32.PostMessageW(hwnd, WM_COMMAND, cmd, 0)


def shot(name):
    time.sleep(1)
    r = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    ImageGrab.grab((r.left, r.top, r.right, r.bottom)).save(out / f"{name}.png")


wait("창 생성", lambda: user32.FindWindowW("NodyPulseNativeWidget", None))
hwnd = user32.FindWindowW("NodyPulseNativeWidget", None)
wait("상세 모드 크기", lambda: size() == (356, 348))
time.sleep(3)
shot("1-loaded")

click(356 - 62, 46 + 42)  # 모델 변경 ▾
time.sleep(1)
shot("2-menu")
click(100, 46 + 57 + 30 + 14)  # 목록 첫 줄 (gemma3:12b)
expected = [["unload", "qwen2.5-coder:14b"], ["load", "gemma3:12b"]]
wait("기존 모델 언로드 후 새 모델 로드", lambda: mock_ollama.state["calls"] == expected)
time.sleep(1)
shot("3-swapped")

click(356 - 92, 19)  # Mini
wait("미니 모드 크기", lambda: size() == (286, 222))
shot("4-mini")
click(286 - 92, 19)  # Full
wait("상세 모드 복귀", lambda: size() == (356, 348))

command(CMD_TOGGLE_VIS)
wait("숨기기", lambda: not user32.IsWindowVisible(hwnd))
command(CMD_TOGGLE_VIS)
wait("다시 보이기", lambda: user32.IsWindowVisible(hwnd))

# 위젯을 띄워 둔 채 20초 동안 쓴 CPU 시간. 윈도우 계측 단위가 약 15.6ms라 그보다 작으면 0으로 나온다.
def cpu_ms():
    t = [wintypes.FILETIME() for _ in range(4)]
    handle = wintypes.HANDLE(int(proc._handle))
    assert ctypes.windll.kernel32.GetProcessTimes(handle, *map(ctypes.byref, t)), "GetProcessTimes 실패"
    return sum((f.dwHighDateTime << 32 | f.dwLowDateTime) for f in t[2:]) / 1e4


before = cpu_ms()
time.sleep(20)
after = cpu_ms()
print(f"20초간 CPU 시간: {after - before:.0f} ms (시작부터 누적 {after:.0f} ms)")

user32.PostMessageW(hwnd, WM_COMMAND, CMD_QUIT, 0)
proc.wait(10)
assert proc.returncode == 0, f"비정상 종료 코드 {proc.returncode:#x}"
print("PASS")

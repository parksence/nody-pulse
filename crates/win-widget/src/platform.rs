//! 자동 실행, 트레이 아이콘, 브라우저 열기처럼 작은 Windows 기능들.

use nody_pulse_core::icon;
use nody_pulse_core::model::LlmState;
use std::mem::size_of;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND};
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_LARGE_ICON, NIIF_USER, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, HICON, LR_DEFAULTCOLOR, SW_SHOWNORMAL};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("NodyPulse");

fn run_command() -> Option<Vec<u16>> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"\0", exe.display()).encode_utf16().collect())
}

/// 지금 이 exe가 자동 실행으로 등록되어 있는지. 다른 위치의 exe면 꺼진 것으로 본다.
pub fn autostart_enabled() -> bool {
    let mut buf = [0u16; 1024];
    let mut bytes = size_of::<[u16; 1024]>() as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut bytes),
        )
    };
    rc == ERROR_SUCCESS && run_command().is_some_and(|cmd| buf.starts_with(&cmd))
}

pub fn set_autostart(on: bool) -> Result<(), String> {
    let rc = unsafe {
        if on {
            let cmd = run_command().ok_or("실행 파일 위치를 알 수 없습니다")?;
            let bytes = (cmd.len() * 2) as u32;
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, Some(cmd.as_ptr() as *const _), bytes)
        } else if autostart_enabled() {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME)
        } else {
            ERROR_SUCCESS
        }
    };
    rc.ok().map_err(|e| format!("자동 실행 설정 실패: {}", e.message()))
}

pub fn copy_text(owner: HWND, text: &str) -> windows::core::Result<()> {
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        OpenClipboard(owner)?;
        let result = (|| {
            EmptyClipboard()?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
            let dst = GlobalLock(mem) as *mut u16;
            if dst.is_null() {
                return Err(windows::core::Error::from_win32());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(mem);
            // 성공하면 메모리의 주인은 클립보드가 된다.
            SetClipboardData(CF_UNICODETEXT, HANDLE(mem.0)).map(|_| ())
        })();
        let _ = CloseClipboard();
        result
    }
}

pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// 앱이 스스로 다시 실행했다는 표시. 이전 프로세스가 끝나기를 기다렸다가 뜬다.
pub const UPDATED_ARG: &str = "--updated";
pub const RESTARTED_ARG: &str = "--restarted";

/// Windows 사용자 표시 언어(BCP-47, 예: "ko-KR", "en-US").
pub fn system_locale() -> String {
    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if len > 1 {
        String::from_utf16_lossy(&buf[..(len as usize - 1)])
    } else {
        "en-US".to_string()
    }
}

/// Windows의 앱 색상 설정이 어두운 모드인지.
pub fn system_dark() -> bool {
    let (mut light, mut bytes) = (1u32, 4u32);
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut light as *mut u32 as *mut _),
            Some(&mut bytes),
        )
    };
    rc == ERROR_SUCCESS && light == 0
}

fn make_icon(rgb: [u8; 3]) -> HICON {
    let ico = icon::ico_file(&[32], rgb);
    // 파일 머리말(6)과 목록 한 칸(16)을 건너뛰면 아이콘 리소스와 같은 형식이다.
    unsafe { CreateIconFromResourceEx(&ico[22..], true, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR).unwrap_or_default() }
}

pub struct Tray {
    hwnd: HWND,
    callback: u32,
    icons: [(LlmState, HICON); 4],
    app_icon: HICON,
    shown: Option<(LlmState, String)>,
}

impl Tray {
    pub fn new(hwnd: HWND, callback: u32) -> Self {
        let icons = [LlmState::Loaded, LlmState::Loading, LlmState::Idle, LlmState::Offline];
        Self { hwnd, callback, icons: icons.map(|s| (s, make_icon(icon::status_rgb(s)))), app_icon: make_icon(icon::BRAND), shown: None }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1001,
            ..Default::default()
        }
    }

    /// 탐색기가 다시 시작되면 아이콘이 사라지므로 그때도 이 함수를 부른다.
    pub fn add(&mut self) {
        self.shown = None;
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE;
        d.uCallbackMessage = self.callback;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        }
        self.update(LlmState::Offline, "Nody Pulse");
    }

    pub fn update(&mut self, state: LlmState, tip: &str) {
        let next = (state, tip.to_string());
        if self.shown.as_ref() == Some(&next) {
            return;
        }
        let mut d = self.data();
        d.uFlags = NIF_TIP | NIF_ICON;
        d.hIcon = self.icons.iter().find(|(s, _)| *s == state).map(|(_, i)| *i).unwrap_or_default();
        copy_wide(&mut d.szTip, tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
        self.shown = Some(next);
    }

    pub fn balloon(&self, title: &str, text: &str) {
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
        d.hBalloonIcon = self.app_icon;
        copy_wide(&mut d.szInfoTitle, title);
        copy_wide(&mut d.szInfo, text);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }

    pub fn remove(&self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
        }
    }
}

fn copy_wide(buf: &mut [u16], text: &str) {
    buf.fill(0);
    let max = buf.len() - 1;
    for (dst, src) in buf.iter_mut().zip(text.encode_utf16().take(max)) {
        *dst = src;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_tray_icon_from_pixels() {
        assert!(!make_icon(icon::BRAND).is_invalid());
    }
}

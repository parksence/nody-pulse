//! 자동 실행, 트레이 아이콘, 브라우저 열기처럼 작은 Windows 기능들.

use nody_pulse_core::icon;
use nody_pulse_core::model::LlmState;
use nody_pulse_core::update;
use std::mem::size_of;
use std::sync::Arc;
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE,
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

pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(target), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// 릴리스 페이지가 최신 태그 주소로 넘겨 주는 것만 읽는다. 기기 정보는 보내지 않는다.
pub fn latest_tag() -> Option<String> {
    let tls = native_tls::TlsConnector::new().ok()?;
    let agent = ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .redirects(0)
        .timeout(Duration::from_secs(10))
        .user_agent("nody-pulse")
        .build();
    let resp = agent.get(update::RELEASES_URL).call().ok()?;
    update::tag_from_url(resp.header("location")?).map(str::to_string)
}

pub fn status_icon(state: LlmState) -> HICON {
    let ico = icon::ico_file(&[32], icon::status_rgb(state));
    // 파일 머리말(6)과 목록 한 칸(16)을 건너뛰면 아이콘 리소스와 같은 형식이다.
    unsafe { CreateIconFromResourceEx(&ico[22..], true, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR).unwrap_or_default() }
}

pub struct Tray {
    hwnd: HWND,
    callback: u32,
    icons: [(LlmState, HICON); 4],
    shown: Option<(LlmState, String)>,
}

impl Tray {
    pub fn new(hwnd: HWND, callback: u32) -> Self {
        let icons = [LlmState::Loaded, LlmState::Loading, LlmState::Idle, LlmState::Offline];
        Self { hwnd, callback, icons: icons.map(|s| (s, status_icon(s))), shown: None }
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
        d.dwInfoFlags = NIIF_WARNING;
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
        assert!(!status_icon(LlmState::Loaded).is_invalid());
    }

    /// 네트워크가 필요해 CI에서만 따로 실행한다.
    #[test]
    #[ignore]
    fn finds_latest_release() {
        let tag = latest_tag().expect("태그를 읽지 못함");
        assert!(update::is_newer(&tag, "0.0.1"), "{tag}");
    }
}

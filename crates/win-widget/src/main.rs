#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod renderer;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod settings_scene;
#[cfg(windows)]
mod state;
#[cfg(windows)]
mod updater;
#[cfg(windows)]
mod worker;

#[cfg(windows)]
fn main() {
    if let Err(e) = app::run() {
        eprintln!("nody-pulse error: {e:?}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("nody-pulse는 Windows 전용입니다. macOS는 NodyPulse.app을, 그 밖에는 nody-pulse-agent를 사용하세요.");
}

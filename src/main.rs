#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod autostart;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod f1_widget;
#[cfg(windows)]
mod glass;
#[cfg(windows)]
mod launcher;
#[cfg(windows)]
mod launcher_widget;
#[cfg(windows)]
mod layout;
#[cfg(windows)]
mod media_widget;
#[cfg(any(windows, test))]
mod pomodoro;
#[cfg(windows)]
mod providers;
#[cfg(windows)]
mod telemetry_widget;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod win32;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match app::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("NanoDeck: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("NanoDeck requires Windows Explorer on Windows 10 or 11.");
    std::process::exit(1);
}

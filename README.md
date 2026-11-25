# NanoDeck

Milestone 0 provides a single `HH:MM:SS` local-time clock in the upper-right of the Windows desktop. The **NanoDeck** notification-area icon opens the **Show/Hide** and **Quit** menu.

## Run

If a release executable is already available, run it from the repository directory. This route works without Cargo.

```powershell
.\target\release\NanoDeck.exe
```

If Windows puts the tray icon in the notification-area overflow, open **Show hidden icons**.

## Build from source

Use Windows 10 or 11 with Explorer and Rust 1.92 or later. For the default Rust MSVC toolchain, install the Visual Studio C++ Build Tools with a Windows SDK. Run this command from the repository directory.

```powershell
cargo run --release
```

## Check Milestone 0

- Move a normal app window over the clock. Press **Win+D** to show the desktop, then press it again to restore the app window. The clock should be visible on the desktop and covered by the app window when it returns.
- Toggle **Show/Hide** to hide the clock, wait a few seconds, then toggle it again. The clock should immediately show the current time.
- With the clock visible and hidden, check the taskbar and **Alt+Tab** for a NanoDeck entry. Use **Quit** to remove the tray icon and exit.

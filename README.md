# NanoDeck

NanoDeck displays a single `HH:MM:SS` local-time clock on the Windows desktop. It starts in the upper-right by default.

## Run

After building this version for release, run it from the repository directory. This route works without Cargo.

```powershell
.\target\release\NanoDeck.exe
```

If Windows puts the tray icon in the notification-area overflow, open **Show hidden icons**.

## Edit the layout

- Open the **NanoDeck** tray menu and turn on **Edit Layout**. Drag the clock by its dashed outline or anywhere inside it. NanoDeck saves the position when you release the mouse.
- Turn off **Edit Layout** to send clicks through the clock to the desktop.
- **Show/Hide** saves whether the clock is visible. **Reset Layout** returns the clock to the default position on the primary monitor.

NanoDeck stores the clock's desktop coordinates (`x` and `y`, signed decimal integers) and visibility (`visible`, a boolean) in `%APPDATA%\NanoDeck\config.toml`. A missing or invalid file restores the defaults. On startup, an off-screen position is clamped to the nearest monitor's work area.

## Build from source

Use Windows 10 or 11 with Explorer and Rust 1.92 or later. For the default Rust MSVC toolchain, install the Visual Studio C++ Build Tools with a Windows SDK. Run this command from the repository directory.

```powershell
cargo run --release
```

## Check Milestone 0

- Move a normal app window over the clock. Press **Win+D** to show the desktop, then press it again to restore the app window. The clock should be visible on the desktop and covered by the app window when it returns.
- Toggle **Show/Hide** to hide the clock, wait a few seconds, then toggle it again. The clock should immediately show the current time.
- With the clock visible and hidden, check the taskbar and **Alt+Tab** for a NanoDeck entry. Use **Quit** to remove the tray icon and exit.

## Milestone 0 baseline

The M0 release build used Slint's `MinimalSoftwareWindow` software renderer and Rust 1.100.0 on the `x86_64-pc-windows-gnu` host. With the clock visible and the desktop idle, process CPU time increased by 0.0625 seconds over a 60.009-second sample. That is **0.1042% of one logical CPU**, or **0.0065% of total CPU capacity** across 16 logical CPUs.

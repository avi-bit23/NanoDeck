# NanoDeck

NanoDeck puts a local clock and a 25-minute Pomodoro timer on the Windows desktop. Both cards start in the upper-right corner and use Slint's software renderer.

## Run

Use Windows 10 or 11 with Explorer and Rust 1.92 or later. For the default Rust MSVC toolchain, install the Visual Studio C++ Build Tools with a Windows SDK. From the repository directory, run:

```powershell
cargo run --release
```

You can also run a previously built release directly with `.\target\release\NanoDeck.exe`. If Windows places the tray icon in the notification-area overflow, open **Show hidden icons**.

## Clock, Pomodoro, and layout

- The clock defaults to 24-hour time with a day and date stamp. In the **NanoDeck** tray menu, toggle **12-hour clock** to add AM/PM and **Show seconds** to reveal the seconds pill.
- Click **Start** to begin a 25-minute session, **Pause** to hold it, and **Start** to resume it. **Reset** returns to 25:00. A finished session shows 00:00 until you start again or reset.
- Use **Edit Layout** and drag anywhere on the cards to move them together. The position saves when you release the mouse. Turn off **Edit Layout** to enable the Pomodoro buttons and let clicks on the rest of the cards reach the desktop.
- **Show/Hide** saves whether both cards are visible. A running Pomodoro keeps counting while hidden. **Reset Layout** places both cards at their default position on the primary monitor.

NanoDeck stores desktop coordinates (`x` and `y`), visibility (`visible`), clock format (`clock_12h`), and seconds visibility (`show_seconds`) in `%APPDATA%\NanoDeck\config.toml`. Existing configs without clock preferences use the defaults. A missing or invalid file restores the defaults. On startup, an off-screen position is clamped to the nearest monitor's work area.

## Windows checks

- Cover the cards with a normal app window. Press **Win+D** to expose the cards, then press it again to restore the covering window.
- With the cards exposed, click **Start** or **Reset**. Click elsewhere on the cards to check that the desktop still receives the click. In **Edit Layout**, drag the cards by either card.
- Check the taskbar and **Alt+Tab** with the cards visible and hidden. Toggle visibility and clock options, then quit and reopen NanoDeck to verify the saved settings.

## Milestone 2 performance

The Windows release build used Slint's software renderer and Rust 1.100.0 on `x86_64-pc-windows-gnu`. Both cards were visible, the seconds pill was hidden, and the Pomodoro was ready at 25:00.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.454 seconds | 0.000% of one logical CPU | < 0.5% |
| Peak private working set | 2.724 MB (2,723,840 bytes) | < 40 MB |

Idle CPU uses the change in process CPU time over the sample. Private working set uses the peak of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Milestone 0 baseline

The M0 release build used Slint's `MinimalSoftwareWindow` software renderer and Rust 1.100.0 on the `x86_64-pc-windows-gnu` host. With the clock visible and the desktop idle, process CPU time increased by 0.0625 seconds over a 60.009-second sample. That is **0.1042% of one logical CPU**, or **0.0065% of total CPU capacity** across 16 logical CPUs.

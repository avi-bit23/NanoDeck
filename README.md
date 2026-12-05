# NanoDeck

NanoDeck puts a local clock, a 25-minute Pomodoro timer, System Telemetry, and Now Playing on the Windows desktop. The cards start in the upper-right corner and use Slint's software renderer.

## Run

Use Windows 10 version 1809 or later, or Windows 11, with Explorer and Rust 1.92 or later. For the default Rust MSVC toolchain, install the Visual Studio C++ Build Tools with a Windows SDK. From the repository directory, run:

```powershell
cargo run --release
```

You can also run a previously built release directly with `.\target\release\NanoDeck.exe`. If Windows places the tray icon in the notification-area overflow, open **Show hidden icons**.

## Widgets and layout

- The clock defaults to 24-hour time with a day and date stamp. In the **NanoDeck** tray menu, toggle **12-hour clock** to add AM/PM and **Show seconds** to reveal the seconds pill.
- Click **Start** to begin a 25-minute session, **Pause** to hold it, and **Start** to resume it. **Reset** returns to 25:00. A finished session shows 00:00 until you start again or reset.
- **System Telemetry** shows CPU load, RAM used and total in GB, and battery charge when Windows reports it. CPU and RAM turn orange above 85% utilization. Battery turns orange when Windows reports low or critical charge. The CPU value appears after the first two-second sampling interval.
- **Show/Hide** controls the clock and Pomodoro together. A running Pomodoro keeps counting while hidden. **Show System Telemetry** and **Hide System Telemetry** control telemetry independently. Hiding it stops telemetry polling.
- **Now Playing** follows the current Windows media session. It shows the track title and artist with Previous, Play/Pause, and Next controls. Windows determines which commands the media app supports. **Show Now Playing** and **Hide Now Playing** control the card independently. Hiding it disconnects its media subscriptions.
- In **Edit Layout**, drag Now Playing, telemetry, or the clock and Pomodoro pair. Each position saves when you release the mouse. Turn off **Edit Layout** to enable the buttons and pass other clicks through to the desktop. **Reset Layout** restores the default positions on the primary monitor.

NanoDeck stores desktop coordinates and visibility in `%APPDATA%\NanoDeck\config.toml`. The clock and Pomodoro use `x`, `y`, and `visible`. System Telemetry uses `telemetry_x`, `telemetry_y`, and `telemetry_visible`. Now Playing uses `media_x`, `media_y`, and `media_visible`. The same file stores `clock_12h` and `show_seconds`. Older configs use defaults for any missing preferences. A missing or invalid file restores the defaults. On startup, an off-screen position is clamped to the nearest monitor's work area.

Telemetry refreshes CPU usage and physical RAM only. On Windows, `sysinfo` reserves an empty process map at startup. NanoDeck never enumerates processes or fills that map.

## Windows checks

- Cover the cards with a normal app window. Press **Win+D** to expose the cards, then press it again to restore the covering window.
- With the cards exposed, click **Start** or **Reset** and try the Now Playing controls with an active media session. Check that telemetry and the card areas outside the buttons pass clicks through to the desktop. In **Edit Layout**, drag telemetry and Now Playing independently of the clock and Pomodoro pair.
- Check the taskbar and **Alt+Tab** with the cards visible and hidden. Toggle each widget and change clock options, then quit and reopen NanoDeck to verify the saved settings.

## Milestone 4 performance

The Windows release build used Slint's software renderer and Rust 1.100.1 on `x86_64-pc-windows-msvc`. The clock, Pomodoro, System Telemetry, and Now Playing were all visible. The seconds pill was hidden, Pomodoro was ready at 25:00, and Now Playing had no active session.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.936 seconds | 0.098% of one logical CPU | < 0.5% |
| Peak private working set | 7.758 MB (7,757,824 bytes) | < 40 MB |

Process CPU time increased by 0.0625 seconds. Private working set is the highest of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Milestone 3 performance

The Windows release build used Slint's software renderer and Rust 1.100.0 on `x86_64-pc-windows-gnu`. System Telemetry, the clock, and Pomodoro were visible. The clock seconds pill was hidden, and Pomodoro was ready at 25:00.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.184 seconds | 0.099% of one logical CPU | < 0.5% |
| Peak private working set | 6.943 MB (6,942,720 bytes) | < 40 MB |

Process CPU time increased by 0.0625 seconds over the sample. Private working set is the peak of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Milestone 2 performance

The Windows release build used Slint's software renderer and Rust 1.100.0 on `x86_64-pc-windows-gnu`. Both cards were visible, the seconds pill was hidden, and the Pomodoro was ready at 25:00.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.454 seconds | 0.000% of one logical CPU | < 0.5% |
| Peak private working set | 2.724 MB (2,723,840 bytes) | < 40 MB |

Idle CPU uses the change in process CPU time over the sample. Private working set uses the peak of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Milestone 0 baseline

The M0 release build used Slint's `MinimalSoftwareWindow` software renderer and Rust 1.100.0 on the `x86_64-pc-windows-gnu` host. With the clock visible and the desktop idle, process CPU time increased by 0.0625 seconds over a 60.009-second sample. That is **0.1042% of one logical CPU**, or **0.0065% of total CPU capacity** across 16 logical CPUs.

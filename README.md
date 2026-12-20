# NanoDeck

NanoDeck puts a local clock, a 25-minute Pomodoro timer, System Telemetry, Now Playing, an F1 next-session countdown, and a Launcher on the Windows desktop. The widgets start in the upper-right corner and use Slint's software renderer.

## Build and run

Use Windows 10 version 1809 or later, or Windows 11, with Explorer and Rust 1.92 or later. For the default Rust MSVC toolchain, install the Visual Studio C++ Build Tools with a Windows SDK. Build and launch from the repository directory.

```powershell
cargo build --release --locked
.\target\release\NanoDeck.exe
```

The release profile uses `opt-level = "z"`, full LTO, `codegen-units = 1`, `strip = true`, and `panic = "abort"`. The resulting `NanoDeck.exe` can run directly from its final location. If Windows places the tray icon in the notification-area overflow, open **Show hidden icons**.

Enable **Start with Windows** from the tray menu to run NanoDeck at sign-in. The menu reads the current registry state when it opens. Enabling writes the quoted executable path as the `NanoDeck` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Disabling removes that value. If you move the executable, toggle the setting off and on from its new location to register the new path. [Windows Run key documentation](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys)

## Widgets and layout

- The clock defaults to 24-hour time with the weekday and day of the month centered above it. In the **NanoDeck** tray menu, toggle **12-hour clock** to add AM/PM and **Show seconds** to reveal the seconds pill, which starts hidden. The clock embeds one font weight, Bebas Neue Regular, under the [SIL Open Font License 1.1](assets/fonts/OFL.txt).
- Click **Start** to begin a 25-minute session, **Pause** to hold it, and **Start** to resume it. **Reset** returns to 25:00. A finished session shows 00:00 until you start again or reset.
- **System Telemetry** shows CPU load, RAM used and total in GB, and battery charge when Windows reports it. CPU and RAM turn orange above 85% utilization. Battery turns orange when Windows reports low or critical charge. The CPU value appears after the first two-second sampling interval.
- **Show/Hide** controls the clock and Pomodoro together. A running Pomodoro keeps counting while hidden. **Show System Telemetry** and **Hide System Telemetry** control telemetry independently. Hiding it stops telemetry polling.
- **Now Playing** follows the current Windows media session. The card shows album art, the track title and artist, and the source app's Windows icon. When the app reports a timeline, the card shows a progress bar with elapsed and remaining time. Windows determines which of the Previous, Play/Pause, and Next commands the media app supports. **Show Now Playing** and **Hide Now Playing** control the card independently. Hiding it disconnects its media subscriptions and releases the art and app icon.
- **F1 Countdown** shows the next Grand Prix, its circuit and country, and the next timed session. It compares Jolpica's UTC start times with the Windows system clock and updates once per minute while visible. The **Show F1 Countdown** and **Hide F1 Countdown** tray commands control it independently. The card passes clicks through to the desktop outside **Edit Layout**.
- **Launcher** opens up to four configured shortcuts through Windows. Use **Show Launcher** and **Hide Launcher** in the tray to control it. Empty slots and the space between them pass clicks through to the desktop outside **Edit Layout**. When a slot is empty, **+ Add app** opens `config.toml` in Notepad so new shortcuts can be added.
- In **Edit Layout**, drag any widget independently. NanoDeck saves its position when you release the mouse. Turn off **Edit Layout** to enable the buttons and pass other clicks through to the desktop, including clicks on the clock digits. **Reset Layout** restores the upper-right stack on the primary monitor with 12 px between widgets. Short work areas can continue the stack in a column to the left.

NanoDeck stores its settings in `%APPDATA%\NanoDeck\config.toml`. The clock uses `x` and `y`, and Pomodoro uses `pomodoro_x` and `pomodoro_y`. They share `visible`. System Telemetry uses `telemetry_x`, `telemetry_y`, and `telemetry_visible`. Now Playing uses `media_x`, `media_y`, and `media_visible`. F1 Countdown uses `f1_x`, `f1_y`, and `f1_visible`. The same file stores `clock_12h` and `show_seconds`. Missing coordinate pairs use the default positions. On startup, NanoDeck clamps off-screen saved positions to the nearest monitor's work area.

Launcher uses `launcher_x`, `launcher_y`, and `launcher_visible`. Quit NanoDeck before editing the shortcut settings, then reopen it. Use slots numbered `1` through `4`, with a label and an absolute file path or HTTP(S) URL. Use single quotes for Windows paths to keep the backslashes literal. Windows file associations determine how scripts open. Set `launcher_N_icon = false` to use the drawn icon for that slot. Web shortcuts and files whose system icons are unavailable use the drawn icon automatically.

```toml
launcher_1_label = "Notepad"
launcher_1_target = 'C:\Windows\System32\notepad.exe'
launcher_2_label = "Calendar"
launcher_2_target = "https://calendar.google.com/"
launcher_2_icon = false
```

Labels allow up to 64 UTF-16 code units and targets up to 2,048. A labeled slot with a missing or bad target briefly shows **Couldn't open** when clicked.

The F1 card loads its last successful schedule from `%APPDATA%\NanoDeck\cache\f1.json` and shows its age. While visible, it refreshes six hours after a successful fetch or waits an hour after a failed attempt. With an empty cache and a failed fetch, it shows **Schedule unavailable**. Jolpica supplies start times, so **Live now** uses estimated windows of 60 minutes for practice and qualifying, 30 minutes for sprint qualifying and the sprint, and two hours for the race. An empty Jolpica schedule displays **Season over**. [Jolpica race endpoint documentation](https://github.com/jolpica/jolpica-f1/blob/main/docs/endpoints/races.md)

To customize the clock, quit NanoDeck, edit `config.toml`, and reopen it. Set `clock_digit_color` and `clock_date_color` to quoted six-digit RGB hex values in `#RRGGBB` format. Omit either key to use the light theme color. Add a single-line tagline with `clock_tagline = "Make it count"`. Omit it or use an empty string to show just the weekday and day.

Telemetry refreshes CPU usage and physical RAM only. On Windows, `sysinfo` reserves an empty process map at startup. NanoDeck never enumerates processes or fills that map.

## Windows checks

- Cover the cards with a normal app window. Press **Win+D** to expose the cards, then press it again to restore the covering window.
- With the cards exposed, click **Start** or **Reset**, try the Now Playing controls with an active media session, and try Launcher slots with working and missing targets. Check that the clock digits, telemetry, empty Launcher slots, and the card areas outside the buttons pass clicks through to the desktop. In **Edit Layout**, drag the clock and each card independently. Use **Reset Layout** to check the gaps between the cards.
- Check the taskbar and **Alt+Tab** with the cards visible and hidden. Toggle each widget and change clock options, then quit and reopen NanoDeck to verify the saved settings.

## Milestone 6 performance

The Windows 11 release (build 26300, Rust 1.100.1, `x86_64-pc-windows-msvc`) was **5,873,664 bytes**. All six widgets were enabled in Explorer using Slint's software renderer. The clock seconds pill was hidden, Pomodoro was ready at 25:00, F1 had a fetched schedule, and Launcher had four configured shortcuts.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 62.586 seconds | 0.250% of one logical CPU | < 0.5% |
| Peak private working set | 12.784 MB (12,783,616 bytes) | < 25 MB |

Process CPU time increased by 0.15625 seconds. Peak private working set is the highest of 61 one-second samples of Windows' **Working Set - Private** counter.

## Milestone 5 performance

The Windows 11 release build (build 26300, Rust 1.100.1, `x86_64-pc-windows-msvc`) used Slint's software renderer. The clock, Pomodoro, System Telemetry, Now Playing, and F1 Countdown were all enabled in Explorer. The clock seconds pill was hidden, Pomodoro was ready at 25:00, and the F1 card had a fetched Jolpica schedule.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 62.698 seconds | 0.374% of one logical CPU | < 0.5% |
| Peak private working set | 11.809 MB (11,808,768 bytes) | < 25 MB |

Process CPU time increased by 0.234375 seconds. Peak private working set is the highest of 61 one-second samples of Windows' **Working Set - Private** counter. An earlier sample taken during development activity measured 0.697% CPU and 12,054,528 bytes before the settled run.

## Now Playing frosted card performance

The Windows 11 release build (build 26300, Rust 1.100.1, `x86_64-pc-windows-msvc`) used Slint's software renderer. All four widgets were shown, the seconds pill was hidden, Pomodoro was ready at 25:00, and the active Brave media session was paused.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.908 seconds | 0.147% of one logical CPU | < 0.5% |
| Peak private working set | 9.994 MB (9,994,240 bytes) | < 25 MB |

Process CPU time increased by 0.09375 seconds. Peak private working set is the highest of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Clock restyle performance

The Windows release build used Slint's software renderer and Rust 1.100.1 on `x86_64-pc-windows-msvc`. All four widgets were visible, the seconds pill was hidden, Pomodoro was ready at 25:00, and Now Playing had a media session.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.633 seconds | 0.246% of one logical CPU | < 0.5% |
| Peak private working set | 8.163 MB (8,163,328 bytes) | < 25 MB |

Process CPU time increased by 0.15625 seconds. Peak private working set is the highest of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Milestone 4 performance

The Windows release build used Slint's software renderer and Rust 1.100.1 on `x86_64-pc-windows-msvc`. The clock, Pomodoro, System Telemetry, and Now Playing were all visible. The seconds pill was hidden, Pomodoro was ready at 25:00, and Now Playing had no active session.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.936 seconds | 0.098% of one logical CPU | < 0.5% |
| Peak private working set | 7.758 MB (7,757,824 bytes) | < 25 MB |

Process CPU time increased by 0.0625 seconds. Private working set is the highest of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Milestone 3 performance

The Windows release build used Slint's software renderer and Rust 1.100.0 on `x86_64-pc-windows-gnu`. System Telemetry, the clock, and Pomodoro were visible. The clock seconds pill was hidden, and Pomodoro was ready at 25:00.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.184 seconds | 0.099% of one logical CPU | < 0.5% |
| Peak private working set | 6.943 MB (6,942,720 bytes) | < 25 MB |

Process CPU time increased by 0.0625 seconds over the sample. Private working set is the peak of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Milestone 2 performance

The Windows release build used Slint's software renderer and Rust 1.100.0 on `x86_64-pc-windows-gnu`. Both cards were visible, the seconds pill was hidden, and the Pomodoro was ready at 25:00.

| Metric | Measured | Budget |
| --- | ---: | ---: |
| Idle CPU over 63.454 seconds | 0.000% of one logical CPU | < 0.5% |
| Peak private working set | 2.724 MB (2,723,840 bytes) | < 25 MB |

Idle CPU uses the change in process CPU time over the sample. Private working set uses the peak of 61 one-second samples from Windows' **Working Set - Private** process counter.

## Milestone 0 baseline

The M0 release build used Slint's `MinimalSoftwareWindow` software renderer and Rust 1.100.0 on the `x86_64-pc-windows-gnu` host. With the clock visible and the desktop idle, process CPU time increased by 0.0625 seconds over a 60.009-second sample. That is **0.1042% of one logical CPU**, or **0.0065% of total CPU capacity** across 16 logical CPUs.



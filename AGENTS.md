# NanoDeck

Windows desktop widget engine. Rust + Slint. Single process, tray-controlled.

## Stack
- Rust + Slint on Windows (`stable-x86_64-pc-windows-msvc`).

## Architecture / budget
- Event-driven, zero-idle-CPU design. No continuous render loops or heavy polling.
- Target <25 MB RAM private working set with all widgets enabled; idle CPU < 0.5%.
- Use Slint software renderer. No Electron, no WebView, no async runtime unless justified.
- Update UI only when values change.

## Design system
- Visual direction: Obsidian glass (`#08070DE0`) / Nothing OS industrial glass aesthetic.
- Default widget layout must be clean and non-overlapping.
- Design tokens live only in `ui/theme.slint`. No hardcoded colors elsewhere.

## Code / dependency rules
- Prefer small crates (`ureq` over `reqwest`). Ask before adding any dependency.
- Every `unsafe` / Win32 block needs a `// SAFETY:` comment.
- Verify crate versions on crates.io; never guess.
- Name is NanoDeck everywhere.

## Build / verification
- Before running `cargo build` or `cargo build --release`, always terminate any running `NanoDeck.exe` (`taskkill /IM NanoDeck.exe /F` or PowerShell `Stop-Process -Name NanoDeck -Force -ErrorAction SilentlyContinue`) to avoid locked-binary errors.
- After any `.rs` or `.slint` edit, run `cargo check` and `cargo test`.
- Never invent CSS-style properties in `.slint` files.

## Workflow
- Work one milestone at a time. Stop when its acceptance criteria pass.
- Report what could not be verified (e.g., Win32/runtime behavior).

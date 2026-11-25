# NanoDeck
Windows desktop widget engine. Rust + Slint. Single process, tray-controlled.

## Hard rules
- Budget: private working set < 40 MB with all widgets on; idle CPU < 0.5%.
- Use Slint's software renderer. No Electron, no WebView, no async runtime unless justified.
- No continuous render loops. Update UI only when values change.
- Prefer small crates (ureq over reqwest). Ask before adding any dependency.
- Every unsafe/Win32 block needs a `// SAFETY:` comment.
- Verify crate versions on crates.io; never guess.
- Design tokens live only in ui/theme.slint. No hardcoded colors elsewhere.
- Name is NanoDeck everywhere.

## Workflow
- Work on one milestone at a time. Stop when its acceptance criteria pass.
- Run `cargo clippy` and `cargo test` before finishing.
- Report what you could not verify (e.g. Win32 behavior).
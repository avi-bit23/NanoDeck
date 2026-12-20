---
name: nanodeck-anti-slop
description: >-
  Use when reviewing or polishing any NanoDeck UI change before completion.
  Blocks flashy gradients, blurry shadows, clutter, redundant labels, and
  generic dashboard filler; enforces industrial-glass restraint plus a
  checklist for hardcoded colors, overlapping bounds, and idle CPU polling.
---

# NanoDeck Anti-Slop

## Core principle

NanoDeck's visual direction is **Obsidian glass (`#08070DE0`) / Nothing OS
industrial glass**: quiet dark surfaces, crisp hairline borders, one clear
number per widget, restrained violet/orange accents, and zero decoration that
does not help at-a-glance reading. Every pixel must earn its place on a
desktop that is usually covered by real work.

The goal is not "more designed." The goal is **calmer, clearer, and faster to
scan** — and still event-driven with near-zero idle CPU.

## Hard bans

### Visual noise

- **No flashy gradients**: no multi-stop color gradients, neon fades,
  rainbow accents, glowing edges, animated or shifting backgrounds. Flat fills
  use `Theme.card-surface` / `Theme.transparent`; frosted cards only use the
  existing `glass-image` generated from `Theme.glass-*` tokens in
  `src/glass.rs` with `glass-highlight-stop: 0.36`.
- **No soft blurry shadows**: no `box-shadow`, drop shadows, blur filters,
  glow halos, or radial spotlight backdrops. Separation comes from a 1px
  `Theme.card-border` / `Theme.glass-border` hairline and spacing.
- **No extra glass layers**: do not stack another translucent rectangle,
  glass overlay, or blur panel on top of an existing card or glass image.
- **No saturation as decoration**: `Theme.accent-violet` is for the primary
  action/progress; `Theme.alert-orange` is only for warning/error/completed
  state. Everything else stays in the existing text/muted/surface tokens.
- **No ornamental icons or dividers**: do not add status dots, sparkles,
  gradient rings, decorative pills, progress rings, or separator lines that
  do not carry state. Existing glyphs are functional (media controls, source
  fallback, missing-art fallback, launcher fallback).

### Clutter and redundant labels

- **One primary datum per widget**. Do not add secondary KPIs, counters,
  "quick stats," mini charts, sparklines, or donut gauges to any card.
- **No redundant labels**: no repeated widget title inside the body, no
  "Status: healthy", "CPU Usage: 42%", "Now Playing: ..." prefixes, no helper
  sentences explaining obvious controls, and no extra subtitles that restate
  the primary value. Existing labels stay as-is: "Pomodoro", "System
  Telemetry", "Launcher", "Nothing playing", "Unknown track", "Add in
  config.toml", "Couldn't open", "Schedule unavailable".
- **No generic dashboard filler**: no welcome banners, motivational quotes,
  weather widgets, "All systems operational" badges, uptime counters, fake
  activity, placeholder metrics, onboarding tips, settings gears, search
  bars, tabs, or upsell/CTA buttons inside cards.
- **No extra chrome**: no inner cards, nested panels, drop caps, decorative
  badges, tooltips, toasts, modals, or hover-only controls without a real
  functional need. Desktop widgets are glanceable without hover.
- **No motion clutter**: no pulsing "live" dots, marquee text, breathing
  highlights, bouncing icons, or continuous animation. Prefer immediate
  redraw on value change.

### Performance and scope

- **No idle CPU polling or continuous render loops**. NanoDeck targets
  `< 0.5%` idle CPU and `< 25 MB` private working set. UI must update only
  when a value changes. Do not add a Slint `Timer`, repeating animation,
  `changed` feedback loop, polling thread, async runtime, or periodic redraw
  for visual polish. Tick scheduling belongs to the existing event-driven
  Rust code, not a new UI timer.
- **No new dependencies** for styling, icons, blur, shadows, or animation.
  NanoDeck uses the Slint software renderer only — no Electron, WebView, or
  GPU effect path. Ask before adding any dependency.
- **No new runtime resources** on hidden widgets: hiding a widget must still
  stop its work. Do not add background loading, image decoding, or polling in
  the name of visual polish.
- **No invented CSS or Win32 shortcuts**: Slint native properties only; any
  `unsafe`/Win32 block requires a `// SAFETY:` comment and a real need.

## Allowed design expression

Restraint does not mean featureless. Keep the existing grammar:

- Flat `Card` (`Theme.card-surface`, `card-radius: 16px`, 1px
  `Theme.card-border`, 16px padding) for Pomodoro and Telemetry.
- Pre-rendered frosted glass only on `MediaWindow`, `F1Window`, and
  `LauncherWindow`, with their existing `glass-*` properties and radius.
- Transparent `ClockWindow`; no card around the clock.
- Clear type hierarchy using `Theme.label-font-family` and `Digits`
  (`Theme.digits-font-family` / Consolas) and the existing font-size tokens.
- Functional accent: violet for Start/Pause and normal progress; orange for
  warnings, failures, and finished states.
- Generous whitespace, right/left alignment on a consistent grid, and quiet
  empty states.

## Temptation → replacement

| Tempting addition | Why rejected | Use instead |
| --- | --- | --- |
| `box-shadow` / glow | Slint has no such effect; looks soft and generic | 1px `Theme.card-border` or existing `glass-border` |
| Extra gradient overlay | Flashy, harms contrast, software renderer cost | Existing `Card` fill or `glass-image` only |
| "CPU Usage" heading + "Status" copy | Redundant labels and clutter | `MetricRow` label "CPU"/"RAM"/"Battery" + right-aligned `Digits` |
| Sparkline / mini chart | Unreadable at desktop glance distance and added redraw work | Existing 5px utilization bar with `accent-violet` / `alert-orange` |
| Animated pulsing status dot | Idle animation/CPU and visual noise | Static state color or existing text state |
| New accent color | Breaks palette discipline | Add a semantic token to `ui/theme.slint` only if truly necessary; otherwise `accent-violet` / `alert-orange` |
| Decorative settings/search/tab row | Generic dashboard filler | Nothing unless a required product feature demands it |
| Hover tooltip for truncated title | Hidden complexity; unnecessary if text elides cleanly | Bounded width + `overflow: elide` |

## Pre-completion checklist for ANY UI change

Do not declare a UI task complete until every box is checked:

- [ ] **No hardcoded colors**: every color is a `Theme.*` token; no hex
      literal was added outside `ui/theme.slint`; `card-surface` remains
      `#08070DE0`-based and glass tokens retain their alpha values.
- [ ] **No overlapping bounds**: cards, text, badges, icons, buttons, and
      progress rows do not overlap; long titles/artists/labels are bounded
      and elided; Clock stays 336px wide and cards stay 340px wide; default
      stack placement still follows `desktop-inset: 24px` +
      `widget-gap: 12px` column math, including wrap and no-battery Telemetry.
- [ ] **No idle CPU polling introduced**: no new timers, continuous
      animations, render/tick loops, threads, async runtime, or hidden-widget
      work; updates occur only when values change; no new dependencies.
- [ ] **No forbidden CSS or effects**: no flexbox, `box-shadow`,
      `backdrop-filter`, CSS transitions, `z-index`, blur, or invented
      properties; only native Slint 1.18 syntax.
- [ ] **Restraint holds**: no flashy gradients, soft shadows, clutter,
      redundant labels, generic dashboard filler, decorative icons/dots, or
      motion noise. One primary datum per widget; accent used only for
      action/alert.
- [ ] **Geometry stays consistent**: nested radii satisfy
      `inner_radius = outer_radius - padding`; borders use
      `Theme.card-border-width` (1px); padding stays `Theme.card-padding`
      (16px) with `card-gap` (8px) inside and `widget-gap` (12px) outside.
- [ ] **Empty/error states remain clean**: Media shows "Nothing playing" /
      "Unknown track" without stale controls; Launcher empty slots show "Add
      in config.toml" and failures show "Couldn't open"; Telemetry removes the
      battery row and shrinks cleanly when absent; F1 keeps its quiet
      unavailable state.
- [ ] **Hit bounds match visuals**: exported button/slot/layout properties
      still align with what is drawn; no new transparent click-blocking layer.
- [ ] **Verification passed**: `cargo check` ran after every `.slint` edit;
      `cargo test` ran after the final `.slint` or `.rs` edit; if a release
      build was made, `NanoDeck.exe` was stopped first. Report any runtime or
      Win32/software-renderer behavior that could not be verified.

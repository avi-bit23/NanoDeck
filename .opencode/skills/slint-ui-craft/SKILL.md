---
name: slint-ui-craft
description: >-
  Use when editing NanoDeck .slint UI files or adding Slint 1.18 widget layout
  for the software renderer. Covers native Slint syntax, explicit geometry,
  allowed layout primitives, forbidden CSS-only properties, exported hit
  bounds, and mandatory cargo check verification.
---

# Slint UI Craft for NanoDeck

## Scope

NanoDeck targets **Slint 1.18.1** with `renderer-software` and `compat-1-2`
(`Cargo.toml`). Every widget is a frameless Slint `Window` rendered through
`MinimalSoftwareWindow`. UI work lives in `ui/theme.slint`, `ui/card.slint`,
and the widget files:

- `ui/clock.slint` — `ClockWindow`
- `ui/pomodoro.slint` — `PomodoroWindow`
- `ui/telemetry.slint` — `TelemetryWindow`
- `ui/media.slint` — `MediaWindow`
- `ui/f1.slint` — `F1Window`
- `ui/launcher.slint` — `LauncherWindow`

Core principle: **use native Slint properties and explicit geometry only**.
If a property is not in the Slint language, it does not exist in NanoDeck.

## Workflow for every `.slint` edit

1. Read `ui/theme.slint` and the owning widget file first. Reuse existing
   tokens and components (`Card`, `Digits`, `LayoutOutline`, `MetricRow`,
   `ShortcutTile`, `TimerButton`, `MediaButton`, `Pill`, `Glyph`, `Note`).
2. Make the smallest edit in native Slint syntax. Do not add CSS, HTML, a
   WebView, or a new dependency for a styling problem.
3. Run `cargo check` after **every** `.slint` edit. Fix all Slint compiler
   diagnostics before moving on.
4. Per `AGENTS.md`, run `cargo test` after any `.slint` or `.rs` edit.
5. Before a release build only, terminate any running `NanoDeck.exe`
   (`taskkill /IM NanoDeck.exe /F` or PowerShell
   `Stop-Process -Name NanoDeck -Force -ErrorAction SilentlyContinue`), then
   build. If runtime/Win32 behavior was not exercised, say so explicitly.

## Native Slint rules

- Declare component properties with types:
  `in property <length>`, `out property <color>`, `in property <bool>`,
  `in property <string>`, `in property <[string]>`, `in property <Metric>`,
  `in property <[LauncherSlot]>`.
- Geometry uses `x`, `y`, `width`, `height`, `parent.width`, `parent.height`,
  and `self.width`. Lengths carry units (`16px`, `0px`, `1px`) or evaluate
  from `<length>` tokens/expressions.
- Flat layout uses explicit `x`/`y`/`width`/`height`. When a flow layout is
  genuinely needed, use `HorizontalLayout` / `VerticalLayout` with `padding`,
  `spacing`, `alignment`, and `horizontal-stretch`. Existing examples:
  `F1Window`'s vertical stack, `ShortcutTile`'s row, and `Launcher`'s slot grid.
- Conditionals use `if condition: Element { ... }`. Repeats use
  `for item[index] in root.model: Element { ... }`. Named elements use
  `name := Component { ... }`.
- Styling uses real Slint properties on `Rectangle`, `Text`, `Image`, `Path`:
  - `Rectangle`: `background`, `border-color`, `border-width`, `border-radius`
  - `Text`: `text`, `color`, `font-family`, `font-size`, `font-weight`,
    `horizontal-alignment`, `vertical-alignment`, `overflow: elide`
  - `Image`: `source`, `image-fit: contain`
  - `Path`: `commands`, `viewbox-width`, `viewbox-height`, `fill`
- Clearing a `Rectangle` fill uses `Theme.transparent`, not a missing property.
- Windows keep `no-frame: true`, `background: Theme.transparent`, `title:
  "NanoDeck"`, and `widget-width` / `widget-height` driven by `Theme` tokens.
  Do not hardcode window dimensions.
- Layering is sibling declaration order (later siblings paint on top). There
  is no CSS `z-index`.
- For state changes, Slint's `animate <property> { duration: ...; easing:
  ...; }` exists, but NanoDeck is a low-idle-CPU desktop widget. Prefer
  immediate redraw unless an animation is clearly justified and event-driven.
  Never use a repeating animation or timer for idle movement.

## Forbidden: invented CSS properties

These are **not** Slint syntax and must never appear in `ui/*.slint`:

- No flexbox or CSS grid: no `display: flex`, `display: grid`,
  `justify-content`, `align-items`, `flex: 1`, or CSS `gap`.
- No `box-shadow`, `text-shadow`, `drop-shadow`, `filter`, or
  `backdrop-filter`.
- No CSS transitions or keyframes: no `transition`, `@keyframes`, or
  `animation`.
- No `z-index`.
- No CSS gradients such as `linear-gradient(...)` or `radial-gradient(...)`.
  Flat fills use `Theme` colors; frosted cards use the pre-rendered
  `glass-image` from `src/glass.rs`.
- No `margin`, `box-sizing`, `border: 1px solid ...` shorthand, pseudo-classes,
  CSS selectors, `calc()`, `rem`, `vw`, or `vh`.
- No `overflow: hidden` / `text-overflow: ellipsis` / `white-space: nowrap`
  CSS trio. Bounded width plus `overflow: elide` is the Slint text pattern.
- No `font-variant-numeric` or CSS typography properties. Monospace alignment
  comes from `Theme.digits-font-family` via `Digits` and fixed slot geometry.

## Software-renderer constraints

- No blur, shadow, or backdrop filter effects: the software renderer has no
  GPU compositing path for them. The frosted look is `glass-image` from
  `src/glass.rs` inside a border-only rounded `Rectangle`.
- Slint's software renderer does not clip gradient fills to rounded corners
  (see the comment in `src/glass.rs`). Do not replace a frosted card's
  `glass-image` with a Slint gradient fill without verifying corner clipping.
- Keep text boxes and digit slots fixed-size so values cannot shift layout or
  cause constant repaints.
- Preserve exported geometry used by Rust hit-testing and layout:
  - `PomodoroWindow`: `button-top`, `button-height`, `button-width`,
    `toggle-left`, `reset-left`
  - `TelemetryWindow`: `row-step`, `widget-height`, `card-height`
  - `MediaWindow`: `previous-left`, `play-pause-left`, `next-left`,
    `play-top`, `side-top`, `side-size`, `play-size`
  - `LauncherWindow`: `slot-left`, `slot-top`, `slot-width`, `slot-height`,
    `slot-gap`
  - `ClockWindow`: `widget-width`, `widget-height`, `desktop-inset`,
    `widget-gap`
  If a visual control moves, its exported bounds must move with it.

## Correct pattern

```slint
import { Theme } from "theme.slint";
import { Card, Digits } from "card.slint";

export component ExampleWindow inherits Window {
    in property <string> value;
    out property <length> widget-width: Theme.card-width;
    out property <length> widget-height: Theme.pomodoro-height;

    title: "NanoDeck";
    width: root.widget-width;
    height: root.widget-height;
    no-frame: true;
    background: Theme.transparent;
    default-font-family: Theme.label-font-family;
    default-font-size: Theme.label-font-size;

    Card {
        width: root.widget-width;
        height: root.widget-height;

        Digits {
            x: Theme.card-padding;
            y: Theme.card-padding;
            text: root.value;
            font-size: Theme.timer-font-size;
        }
    }
}
```

## Translation table

| CSS habit | NanoDeck Slint |
| --- | --- |
| `display: flex; gap: 8px` | `HorizontalLayout { spacing: Theme.card-gap; }` or explicit `x` math |
| `box-shadow: ...` | 1px border with `Theme.card-border`; frosted cards use `glass-image` |
| `backdrop-filter: blur(...)` | existing `glass-image` + `Theme.glass-border` |
| `transition: ...` | no transition by default; event-driven Slint `animate` only if justified |
| `z-index: 10` | declaration order; move the element later in the component |
| `background: linear-gradient(...)` | `Theme.card-surface` flat fill, or `src/glass.rs` image |
| `width: calc(100% - 32px)` | `parent.width - 2 * Theme.card-padding` |
| `text-overflow: ellipsis` | bounded width + `overflow: elide` |
| `border: 1px solid #fff` | `border-width: Theme.card-border-width; border-color: Theme.card-border;` |

## Pre-submit check

- [ ] No CSS-only property or selector was introduced.
- [ ] All colors come from `Theme` tokens.
- [ ] All dimensions and text boxes are bounded; no clipping or accidental overlap.
- [ ] Exported button/slot/layout bounds still match the visuals.
- [ ] `cargo check` passed after the last `.slint` edit.
- [ ] `cargo test` passed after the last `.slint` edit.

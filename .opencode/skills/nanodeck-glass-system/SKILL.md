---
name: nanodeck-glass-system
description: >-
  Use when choosing colors, borders, radii, glass treatment, typography, or
  numeric alignment in NanoDeck UI. Enforces ui/theme.slint tokens, concentric
  radius geometry, crisp 1px borders, and monospace/tabular alignment for
  ticking Clock, Pomodoro, Telemetry, and F1 numbers.
---

# NanoDeck Glass System

## Core principle

`ui/theme.slint` is the single source of truth for NanoDeck's visual system:
**Obsidian glass (`#08070DE0` card surface) / Nothing OS industrial glass**.
Every color, radius, border, spacing, and type choice must resolve to a token
there. No file other than `ui/theme.slint` may contain literal hex colors.

## Token reference (from `ui/theme.slint`)

### Core surfaces and text

| Token | Value | Use |
| --- | --- | --- |
| `Theme.card-surface` | `#08070DE0` | flat `Card` background |
| `Theme.card-border` | `#FFFFFF1F` | flat card 1px hairline |
| `Theme.elevated-pill` | `#14121F` | clock pills, Reset button, progress track base |
| `Theme.primary-text` | `#F7F5FF` | primary values and labels |
| `Theme.muted-text` | `#8E8B9E` | secondary labels and empty hints |
| `Theme.accent-violet` | `#5424D6` | primary action and normal progress fill |
| `Theme.alert-orange` | `#FF4F00` | warning, failure, finished timer |
| `Theme.transparent` | `#00000000` | frameless windows, subtle controls |
| `Theme.edit-fill` / `Theme.edit-border` | `#00000020` / `#4FA3FF` | edit-mode `LayoutOutline` |
| `Theme.clock-digit-color` | aliases `Theme.primary-text` | clock digits and colon dots |
| `Theme.clock-date-color` | `#DAD8E6` | date / tagline line |

### Frosted glass and media

| Token | Value | Use |
| --- | --- | --- |
| `Theme.glass-highlight` | `#454456E8` | top of pre-rendered glass gradient |
| `Theme.glass-surface` | `#201E2EE6` | middle glass surface |
| `Theme.glass-base` | `#10101BE8` | bottom glass base |
| `Theme.glass-highlight-stop` | `0.36` | highlight-to-surface stop |
| `Theme.glass-border` | `#FFFFFF56` | frosted card 1px hairline |
| `Theme.media-secondary-text` | `#C5C1D0` | artist, venue, session, elapsed/remaining |
| `Theme.media-art-surface` | `#FFFFFF19` | art placeholder, launcher tiles, source badge |
| `Theme.media-progress-track` | `#FFFFFF33` | media progress track |
| `Theme.media-progress-fill` | `#DED8FA` | media progress fill |
| `Theme.media-play-surface` | `#FFFFFF23` | featured play button circle |

Slint hex literals are `#RRGGBB` or `#RRGGBBAA`; preserve the alpha suffix of
the tokens above. Do not approximate transparency with a solid color.

### Geometry and typography tokens

- Core card: `card-border-width: 1px`, `card-radius: 16px`,
  `card-padding: 16px`, `card-width: 340px`, `card-gap: 8px`,
  `widget-gap: 12px`, `desktop-inset: 24px`.
- Clock: `clock-height: 192px`, `clock-digit-top: 22px`,
  `clock-digit-width: 78px`, `clock-colon-width: 24px`,
  `clock-dot-size: 22px`, `clock-first-dot-top: 65px`,
  `clock-dot-spacing: 66px`, `clock-date-font-size: 13px`,
  `clock-font-size: 216px`.
- Pomodoro / shared controls: `pomodoro-height: 142px`,
  `timer-font-size: 36px`, `pill-width: 36px`, `pill-height: 22px`,
  `button-height: 34px`,
  `button-width: (card-width - 2 * card-padding - card-gap) / 2`,
  `button-radius: 8px`.
- Telemetry: `telemetry-heading-height: 22px`,
  `telemetry-row-height: 28px`, `telemetry-bar-height: 5px`,
  `telemetry-height: 2 * card-padding + telemetry-heading-height + 3 * (telemetry-row-height + card-gap)`.
- Media: `media-height: 168px`, `media-art-size: 64px`,
  `media-art-radius: 14px`, `media-radius: media-art-radius + card-padding`,
  `media-badge-size: 24px`, `media-badge-radius: 6px`,
  `media-header-gap: 12px`, `media-title-font-size: 17px`,
  `media-title-height: 23px`, `media-artist-height: 19px`,
  `media-timeline-gap: 11px`, `media-progress-height: 3px`,
  `media-time-gap: 4px`, `media-time-height: 14px`,
  `media-time-font-size: 11px`, `media-button-size: 32px`,
  `media-play-button-size: 36px`, `media-button-gap: 18px`.
- F1: `f1-height: 164px`, `f1-title-font-size: 18px`,
  `f1-countdown-font-size: 28px`, `f1-updated-font-size: 11px`.
- Launcher: `launcher-heading-height: 24px`,
  `launcher-heading-font-size: 18px`, `launcher-slot-height: 44px`,
  `launcher-icon-size: 20px`, `launcher-hint-font-size: 11px`,
  `launcher-height: 2 * card-padding + launcher-heading-height + 2 * (card-gap + launcher-slot-height)`.
- Fonts: `digits-font-family: "Consolas"`, `clock-font-family:
  "Bebas Neue"`, `label-font-family: "Segoe UI"`, `label-font-size: 14px`.

## Rules

### 1. Never hardcode colors outside `ui/theme.slint`

- Every `.slint` file imports `{ Theme } from "theme.slint"` and writes
  `Theme.*` for every color.
- Only `ui/theme.slint` may contain a literal `#` color. This applies to new
  `.slint` files, Rust UI code, and any docs/examples copied into source.
- If a genuinely new semantic color is required, add one named token to
  `Theme` in `ui/theme.slint` and use it everywhere. Do not scatter raw hex
  values at call sites.
- Runtime clock customization (`clock_digit_color`, `clock_date_color`) is
  applied through `ClockWindow.digit-color` / `date-color` properties. Those
  properties already default to `Theme.clock-digit-color` /
  `Theme.clock-date-color`; keep the defaults token-based.
- Accent discipline: `accent-violet` is the main action/progress color;
  `alert-orange` is reserved for warnings, failures, and completed Pomodoro.
  Do not introduce a third accent or use orange decoratively.

### 2. Geometric consistency: `inner_radius = outer_radius - padding`

When a rounded child sits inside a rounded parent inset by the padding on all
sides, its corner radius is:

```text
inner_radius = max(0, outer_radius - padding)
```

Equivalently, `outer_radius = inner_radius + padding`. NanoDeck already
expresses this as:

```slint
out property <length> media-art-radius: Theme.media-art-radius; // 14px
out property <length> media-radius: Theme.media-art-radius + Theme.card-padding; // 30px
```

- The 64px artwork sits 16px inside the media card, so the card radius is
  14px + 16px = 30px, not 16px. Keep these concentric.
- For elements whose height determines the curve (clock pills, colon dots,
  progress bars, circular media buttons), use `border-radius: self.height / 2`
  or `self.width / 2`.
- Use `Theme.button-radius` (8px) for rectangular buttons and launcher tiles;
  use `Theme.media-badge-radius` (6px) for 24px badges. Do not invent
  arbitrary one-off radii.
- Never set a radius larger than half of the shorter side.

### 3. Crisp 1px borders

- Standard cards use `Card`, which binds `border-width:
  Theme.card-border-width` (1px), `border-color: Theme.card-border`, and
  `border-radius: Theme.card-radius`.
- Frosted cards (`MediaWindow`, `F1Window`, `LauncherWindow`) draw a
  border-only rounded `Rectangle` over `glass-image`, using
  `border-width: Theme.card-border-width` and `border-color:
  Theme.glass-border`.
- Do not use 0.5px, 1.5px, or 2px decorative borders. The only 2px strokes are
  edit-mode `LayoutOutline` dashes via `Theme.edit-stroke-width`.
- Avoid stacked borders or border-like nested rectangles; one hairline defines
  the card edge. No `box-shadow` or blur to fake elevation.
- Glass treatment is reserved for cards that receive `glass-image` from Rust
  (`MediaWindow`, `F1Window`, `LauncherWindow`). Pomodoro and Telemetry use
  flat `Card`; the Clock window is transparent.

### 4. Monospace/tabular alignment for ticking numbers

Ticking values must never change width or shift surrounding layout. Use the
shared `Digits` component from `ui/card.slint` (Consolas +
`Theme.primary-text` + vertical centering) and fixed slots:

- **Clock**: `ClockWindow` uses `clock-font-family` ("Bebas Neue") at
  `clock-font-size: 216px` in four fixed digit slots of
  `clock-digit-width: 78px`, with `clock-colon-width: 24px` between pairs.
  Colon dots are fixed 22px circles. Keep the digit/colon x math token-driven;
  the total width is `4 * 78px + 24px = 336px`, not 340px.
- **Pomodoro**: `Digits` at `timer-font-size: 36px` for `mm:ss`; override
  `color` to `Theme.alert-orange` only when `root.finished`.
- **Telemetry**: `MetricRow` uses `Digits` right-aligned at the row's full
  width for CPU, RAM, and Battery values. Labels stay left in
  `Theme.muted-text`; keep `telemetry-row-height` and `row-step` fixed so
  percentages do not jog neighboring rows.
- **F1**: the timed countdown uses `Digits` at `f1-countdown-font-size: 28px`.
  The non-timed fallback ("Schedule unavailable", "Season over", "Live now")
  intentionally uses regular `Text` at `f1-title-font-size` and
  `Theme.primary-text`.
- Media elapsed/remaining times also use `Digits` at
  `media-time-font-size: 11px` for stable left/right alignment.
- Non-ticking labels, headings, titles, and dates use
  `Theme.label-font-family` ("Segoe UI"), not the digits font.
- Do not toggle font weight, font size, or letter spacing on a ticking value
  to indicate state; it causes reflow/jitter. Do not use proportional fonts
  for digits.

## Quick audit

- [ ] Every color is a `Theme.*` token; no new hex outside `ui/theme.slint`.
- [ ] Nested radii follow `inner = outer - padding`; pills/circles use half-size.
- [ ] Borders are `Theme.card-border-width` (1px) with the correct border token.
- [ ] Clock, Pomodoro, Telemetry, and F1 countdown numbers use fixed-width
      `Digits` / clock slots and do not jitter.
- [ ] Glass effects use existing `glass-*` tokens and `glass-image`, not new
      gradients/blur.

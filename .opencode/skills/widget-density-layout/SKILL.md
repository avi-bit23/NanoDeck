---
name: widget-density-layout
description: >-
  Use when arranging NanoDeck desktop widgets, tuning card padding and type
  hierarchy, handling text overflow or empty states, or changing default stack
  placement. Covers glanceable hierarchy, Now Playing title/artist elision,
  Launcher empty slots, and non-overlapping default layout math.
---

# Widget Density & Layout

## Core principle

NanoDeck is a **glanceable Windows desktop overlay**, not a dashboard. Each
widget should communicate one primary datum in under a second from across the
screen, with minimal chrome. Prefer fewer, larger signals over denser tables.
All six widgets share one right-aligned column anchored to the desktop work
area with a 24px inset and 12px gaps.

## Current widget footprints

The card family is **340px wide** (`Theme.card-width`); the **Clock is 336px
wide** (`4 * Theme.clock-digit-width + Theme.clock-colon-width` =
`4 * 78px + 24px`). Never assume the Clock is 340px.

| Widget | Size | Primary datum | Supporting information |
| --- | --- | --- | --- |
| `ClockWindow` | 336 x 192 | 216px time digits | centered date/tagline (13px), optional AM/PM and seconds pills (36 x 22) |
| `PomodoroWindow` | 340 x 142 | 36px `mm:ss` countdown | "Pomodoro" label (or "Pomodoro complete"), Start/Pause and Reset buttons (150 x 34) |
| `TelemetryWindow` | 340 x 162 with battery; 340 x 126 without | CPU, RAM, Battery values (right-aligned `Digits`) | 22px heading area, 28px rows, 5px bars; battery row removed when `has-battery` is false |
| `MediaWindow` | 340 x 168 | track title (17px, semibold) | 64px art, artist (19px), 24px source badge, optional progress bar + times, playback controls |
| `F1Window` | 340 x 164 | Grand Prix title (18px) or timed countdown (28px `Digits`) | venue, session, countdown fallback, updated age (11px) |
| `LauncherWindow` | 340 x 160 | 2x2 shortcut tiles (150 x 44) | "Launcher" heading (18px), per-slot label + optional "Couldn't open" hint |

## Glanceable hierarchy

Use at most three contrast levels per widget:

1. **Primary**: the one value the user checks — Clock digits, Pomodoro
   countdown, Telemetry values, Media track title, F1 Grand Prix title or
   timed countdown, Launcher labels. Use `Theme.primary-text` (or the item's
   existing token override) and the largest type size already defined.
2. **Secondary**: context that explains the primary value — date/tagline,
   artist, venue/session, telemetry labels, Pomodoro heading. Use
   `Theme.muted-text` or `Theme.media-secondary-text`.
3. **Tertiary**: state and metadata — seconds/AM-PM pills, progress times,
   F1 updated age, Launcher hints, drag outline. Keep these at 11–13px and
   never let them compete with the primary value.

Rules:

- Keep one primary action per card. Pomodoro has violet Start/Pause and
  neutral Reset; Media has one filled play button and two icon-only side
  buttons; Launcher tiles are the action.
- Accent color is functional: `Theme.accent-violet` for active action/normal
  progress, `Theme.alert-orange` for warnings/errors/completion only.
- Do not add extra headings, subtitles, badges, stats, or explanatory copy.
- Preserve existing widget labels/copy unless a product change explicitly
  asks for different wording.

## Consistent padding and rhythm

- Every card uses `Theme.card-padding` (16px) on all four edges. Default
  content spans x = 16px to x = 324px inside a 340px card.
- Use `Theme.card-gap` (8px) for spacing **inside** a card; use
  `Theme.widget-gap` (12px) only **between** separate desktop widgets.
- Use `Theme.pill-height` (22px), `Theme.telemetry-row-height` (28px),
  `Theme.launcher-slot-height` (44px), and `Theme.button-height` (34px) rather
  than ad-hoc heights.
- Derive widths from available space:
  `width: parent.width - 2 * Theme.card-padding`,
  `Theme.button-width` (= 150px), or
  `parent.width - self.x - Theme.card-padding - ...`.
- Keep text baselines inside their declared row heights. If content does not
  fit, remove chrome or shorten copy before shrinking padding or type below
  the theme tokens.
- Fixed-height cards must not auto-grow with content. If a conditional row
  (Telemetry battery) changes height, update the exported `widget-height` /
  `card-height` math so the desktop stack and hit bounds stay consistent.

## Text overflow and truncation

Now Playing is the main variable-content risk. At the default 340px width:

- Artwork occupies x = 16..80; header column starts at x = 92
  (`card-padding + media-art-size + media-header-gap`); the source badge
  occupies x = 300..324. The title/artist column is therefore **196px wide**
  at default size.
- Both `track-title` and `artist` use the bounded header width, fixed heights
  (`media-title-height: 23px`, `media-artist-height: 19px`), and
  `overflow: elide`. Never let a long title run under the badge, into the
  artwork, or over the timeline/controls.
- Keep titles single-line. Do not wrap, autoshrink fonts, or widen the header
  into the badge gap (`Theme.media-header-gap: 12px`).
- Use fallback copy for missing data: title falls back to "Unknown track";
  no session shows "Nothing playing" instead of stale metadata.
- Launcher labels use a single bounded line with `overflow: elide`; the
  optional "Couldn't open" hint sits below in `Theme.alert-orange` at
  `launcher-hint-font-size: 11px` and must not push the tile bounds.
- F1's `grand-prix` and `venue` already use `overflow: elide` inside the
  padded `VerticalLayout`; treat session/updated/fallback strings the same
  way if they can grow. Keep `f1-height: 164px` fixed.
- Clock date/tagline is bounded between the two 36px pills with
  `overflow: elide`; keep it centered and vertically centered in the 22px
  pill row.

General rule: **bounded width + `overflow: elide`** is the only accepted
text-overflow mechanism. If a string is server/user supplied, it gets a
bounded box. Do not rely on clipping.

## Clean empty and error states

Empty states should be quiet, centered, and remove the clutter of populated
state:

- **Media `!has-session`**: show only "Nothing playing" centered in
  `Theme.media-secondary-text`; hide artwork, title/artist, badge, timeline,
  and all playback buttons. No placeholder album art or disabled control row.
- **Media missing artwork**: show the centered `Note` glyph on
  `Theme.media-art-surface`; missing source icon falls back to the same
  surface + glyph.
- **Launcher empty slot** (`label == ""`): transparent background, no icon,
  centered text "Add in config.toml" in `Theme.muted-text` at 11px. Do not
  show a fake shortcut, plus icon, or default app name.
- **Launcher failure**: keep the label and show "Couldn't open" in
  `Theme.alert-orange`; do not add a toast or modal.
- **Telemetry no battery**: omit the third row and use
  `card-height = widget-height - row-step` (126px instead of 162px); never
  leave an empty row or "N/A" filler.
- **F1 no timed countdown**: show the existing non-timed text state
  ("Schedule unavailable", "Season over", or "Live now") in primary text at
  the title size; hide empty venue/session lines rather than rendering blanks.
- **Pomodoro finished**: change the heading to "Pomodoro complete" and show
  `00:00` in `Theme.alert-orange`; keep the same two buttons.
- Do not add shimmer loaders, spinners, skeleton blocks, or "Loading..."
  copy. Widgets render the last known value or a quiet empty state.

## Default stack math (non-overlapping)

Default placement is implemented by `default_rectangles` in `src/layout.rs`
and wired in `src/app.rs` using the Clock's exported `desktop-inset` (24px)
and `widget-gap` (12px). Do not hardcode default positions in Slint, and do
not change widget dimensions without rechecking this math.

- Order: **Clock, Pomodoro, Telemetry, Media, F1, Launcher**.
- Start at the upper-right of the primary work area:
  `right = work_area.right - 24`, `top = work_area.top + 24`.
- Each widget is right-aligned: `left = right - width`, `bottom = top +
  height`. After placing it, `top = bottom + 12`.
- Wrap condition: before placing a widget (when the current column already
  has at least one widget), if `top + height > work_area.bottom - 24`, start
  a new column to the left: `right -= column_width + 12`, `top =
  work_area.top + 24`, `column_width = 0`.
- `column_width` is the widest widget placed in the column. With the Clock
  (336px) and cards (340px), the column width is 340px, so the next column's
  right edge shifts left by `340 + 12 = 352px`. The Clock's left edge is 4px
  inside the card column's left edge because it is right-aligned.
- Full default stack height with Telemetry battery:
  `192 + 142 + 162 + 168 + 164 + 160 + 5 * 12 = 1048px` of content, or
  `1096px` including the 24px top/bottom insets. Without battery, Telemetry
  is 126px, so content is `1012px` and total is `1060px`.
- On a 1920 x 1040 work area, the five first widgets fit down to y = 900,
  but Launcher (160px) would end at 1072px past `1040 - 24 = 1016px`, so it
  wraps to a second column at top 24 with right edge `1920 - 24 - 352 = 1544`
  (left 1204), 12px left of the first column's left edge (1556).
- Non-overlap invariant: for every pair of default rectangles, at least one
  of `a.right <= b.left`, `b.right <= a.left`, `a.bottom <= b.top`, or
  `b.bottom <= a.top` must hold. The existing test
  `defaults_fit_real_widget_windows_with_seconds_enabled` checks this for
  several work-area heights.
- If a widget's tested size changes, update its token-derived
  `widget-width` / `widget-height` and re-run `cargo test`; do not patch
  positions by eye.

## Layout pre-submit check

- [ ] Primary datum reads first; secondary/tertiary levels are restrained.
- [ ] 16px card padding and 8px intra-card gap / 12px inter-widget gap are intact.
- [ ] Long Now Playing titles/artists and Launcher labels are bounded and
      `overflow: elide`; no overlap with badge, artwork, timeline, or buttons.
- [ ] Empty/error states use the existing quiet copy and hide stale controls.
- [ ] Clock stays 336px wide; all cards stay 340px wide unless tokens change.
- [ ] Default stack math and workspace tests still produce no overlapping
      rectangles; verify column wrapping and no-battery Telemetry math explicitly.

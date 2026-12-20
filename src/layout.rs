use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::{env, fs};

use crate::win32::{Point, Rect};

const MAX_CONFIG_BYTES: u64 = 32 * 1024;
pub const SHORTCUT_COUNT: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub label: Option<String>,
    pub target: Option<String>,
    pub icon: bool,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self {
            label: None,
            target: None,
            icon: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub position: Option<Point>,
    pub visible: bool,
    pub clock: ClockPreferences,
    pub appearance: ClockAppearance,
    pub pomodoro_position: Option<Point>,
    pub telemetry_position: Option<Point>,
    pub telemetry_visible: bool,
    pub media_position: Option<Point>,
    pub media_visible: bool,
    pub f1_position: Option<Point>,
    pub f1_visible: bool,
    pub launcher_position: Option<Point>,
    pub launcher_visible: bool,
    pub shortcuts: [Shortcut; SHORTCUT_COUNT],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClockPreferences {
    pub twelve_hour: bool,
    pub show_seconds: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClockAppearance {
    pub digit_color: Option<[u8; 3]>,
    pub date_color: Option<[u8; 3]>,
    pub tagline: Option<String>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            position: None,
            visible: true,
            clock: ClockPreferences::default(),
            appearance: ClockAppearance::default(),
            pomodoro_position: None,
            telemetry_position: None,
            telemetry_visible: true,
            media_position: None,
            media_visible: true,
            f1_position: None,
            f1_visible: true,
            launcher_position: None,
            launcher_visible: true,
            shortcuts: Default::default(),
        }
    }
}

impl Layout {
    pub fn positions(&mut self) -> [&mut Option<Point>; 6] {
        [
            &mut self.position,
            &mut self.pomodoro_position,
            &mut self.telemetry_position,
            &mut self.media_position,
            &mut self.f1_position,
            &mut self.launcher_position,
        ]
    }

    pub fn path() -> Option<PathBuf> {
        let appdata = env::var_os("APPDATA").filter(|value| !value.is_empty())?;
        Some(PathBuf::from(appdata).join("NanoDeck").join("config.toml"))
    }

    pub fn load(path: &Path) -> io::Result<Option<Self>> {
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_CONFIG_BYTES {
            return Ok(None);
        }
        Ok(std::str::from_utf8(&bytes).ok().and_then(Self::parse))
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut filename = OsString::from(path.as_os_str());
        filename.push(format!(".{}.tmp", std::process::id()));
        let temporary = PathBuf::from(filename);
        let result = (|| {
            let mut file = fs::File::create(&temporary)?;
            file.write_all(self.to_toml().as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }

    fn to_toml(&self) -> String {
        let mut config = format!(
            "visible = {}\nclock_12h = {}\nshow_seconds = {}\ntelemetry_visible = {}\nmedia_visible = {}\nf1_visible = {}\nlauncher_visible = {}\n",
            self.visible,
            self.clock.twelve_hour,
            self.clock.show_seconds,
            self.telemetry_visible,
            self.media_visible,
            self.f1_visible,
            self.launcher_visible,
        );
        for (prefix, position) in [
            ("", self.position),
            ("pomodoro_", self.pomodoro_position),
            ("telemetry_", self.telemetry_position),
            ("media_", self.media_position),
            ("f1_", self.f1_position),
            ("launcher_", self.launcher_position),
        ] {
            if let Some(Point { x, y }) = position {
                let _ = write!(config, "{prefix}x = {x}\n{prefix}y = {y}\n");
            }
        }
        for (key, color) in [
            ("clock_digit_color", self.appearance.digit_color),
            ("clock_date_color", self.appearance.date_color),
        ] {
            if let Some([r, g, b]) = color {
                let _ = writeln!(config, "{key} = \"#{r:02X}{g:02X}{b:02X}\"");
            }
        }
        if let Some(tagline) = &self.appearance.tagline {
            write_string(&mut config, "clock_tagline", tagline);
        }
        for (index, shortcut) in self.shortcuts.iter().enumerate() {
            let number = index + 1;
            if let Some(label) = &shortcut.label {
                write_string(&mut config, &format!("launcher_{number}_label"), label);
            }
            if let Some(target) = &shortcut.target {
                write_string(&mut config, &format!("launcher_{number}_target"), target);
            }
            if !shortcut.icon {
                let _ = writeln!(config, "launcher_{number}_icon = false");
            }
        }
        config
    }

    // Older configs omit clock preferences or settings for newer widgets.
    fn parse(input: &str) -> Option<Self> {
        let mut x = None;
        let mut y = None;
        let mut visible = None;
        let mut twelve_hour = None;
        let mut show_seconds = None;
        let mut appearance = ClockAppearance::default();
        let mut pomodoro_x = None;
        let mut pomodoro_y = None;
        let mut telemetry_x = None;
        let mut telemetry_y = None;
        let mut telemetry_visible = None;
        let mut media_x = None;
        let mut media_y = None;
        let mut media_visible = None;
        let mut f1_x = None;
        let mut f1_y = None;
        let mut f1_visible = None;
        let mut launcher_x = None;
        let mut launcher_y = None;
        let mut launcher_visible = None;
        let mut shortcuts: [Shortcut; SHORTCUT_COUNT] = Default::default();
        let mut seen_fields = [0; SHORTCUT_COUNT];
        for line in input.lines() {
            let line = trim(line);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=')?;
            let key = trim(key);
            let scalar = trim(value.split_once('#').map_or(value, |(text, _)| text));
            match key {
                "clock_tagline" if appearance.tagline.is_none() => {
                    appearance.tagline = Some(parse_string(value)?);
                }
                "clock_digit_color" if appearance.digit_color.is_none() => {
                    appearance.digit_color = Some(parse_color(&parse_string(value)?)?);
                }
                "clock_date_color" if appearance.date_color.is_none() => {
                    appearance.date_color = Some(parse_color(&parse_string(value)?)?);
                }
                "x" if x.is_none() => x = Some(parse_coordinate(scalar)?),
                "y" if y.is_none() => y = Some(parse_coordinate(scalar)?),
                "visible" if visible.is_none() => visible = Some(scalar.parse().ok()?),
                "clock_12h" if twelve_hour.is_none() => twelve_hour = Some(scalar.parse().ok()?),
                "show_seconds" if show_seconds.is_none() => {
                    show_seconds = Some(scalar.parse().ok()?)
                }
                "pomodoro_x" if pomodoro_x.is_none() => {
                    pomodoro_x = Some(parse_coordinate(scalar)?)
                }
                "pomodoro_y" if pomodoro_y.is_none() => {
                    pomodoro_y = Some(parse_coordinate(scalar)?)
                }
                "telemetry_x" if telemetry_x.is_none() => {
                    telemetry_x = Some(parse_coordinate(scalar)?)
                }
                "telemetry_y" if telemetry_y.is_none() => {
                    telemetry_y = Some(parse_coordinate(scalar)?)
                }
                "telemetry_visible" if telemetry_visible.is_none() => {
                    telemetry_visible = Some(scalar.parse().ok()?)
                }
                "media_x" if media_x.is_none() => media_x = Some(parse_coordinate(scalar)?),
                "media_y" if media_y.is_none() => media_y = Some(parse_coordinate(scalar)?),
                "media_visible" if media_visible.is_none() => {
                    media_visible = Some(scalar.parse().ok()?)
                }
                "f1_x" if f1_x.is_none() => f1_x = Some(parse_coordinate(scalar)?),
                "f1_y" if f1_y.is_none() => f1_y = Some(parse_coordinate(scalar)?),
                "f1_visible" if f1_visible.is_none() => f1_visible = Some(scalar.parse().ok()?),
                "launcher_x" if launcher_x.is_none() => {
                    launcher_x = Some(parse_coordinate(scalar)?)
                }
                "launcher_y" if launcher_y.is_none() => {
                    launcher_y = Some(parse_coordinate(scalar)?)
                }
                "launcher_visible" if launcher_visible.is_none() => {
                    launcher_visible = Some(scalar.parse().ok()?)
                }
                "clock_tagline"
                | "clock_digit_color"
                | "clock_date_color"
                | "x"
                | "y"
                | "visible"
                | "clock_12h"
                | "show_seconds"
                | "pomodoro_x"
                | "pomodoro_y"
                | "telemetry_x"
                | "telemetry_y"
                | "telemetry_visible"
                | "media_x"
                | "media_y"
                | "media_visible"
                | "f1_x"
                | "f1_y"
                | "f1_visible"
                | "launcher_x"
                | "launcher_y"
                | "launcher_visible" => return None,
                _ => {
                    let Some(rest) = key.strip_prefix("launcher_") else {
                        eprintln!("NanoDeck: ignoring unknown config key: {key}");
                        continue;
                    };
                    let Some((number, field)) = rest.split_once('_') else {
                        eprintln!("NanoDeck: ignoring unknown config key: {key}");
                        continue;
                    };
                    let [number @ b'1'..=b'4'] = number.as_bytes() else {
                        eprintln!("NanoDeck: ignoring unknown config key: {key}");
                        continue;
                    };
                    let index = usize::from(number - b'1');
                    let flag = match field {
                        "label" => 1,
                        "target" => 2,
                        "icon" => 4,
                        _ => {
                            eprintln!("NanoDeck: ignoring unknown config key: {key}");
                            continue;
                        }
                    };
                    let first = seen_fields[index] & flag == 0;
                    seen_fields[index] |= flag;
                    let shortcut = &mut shortcuts[index];
                    match field {
                        "label" => {
                            shortcut.label = first.then(|| shortcut_string(value, 64)).flatten()
                        }
                        "target" => {
                            shortcut.target = first.then(|| shortcut_string(value, 2048)).flatten()
                        }
                        _ => shortcut.icon = first && scalar == "true",
                    }
                }
            }
        }
        Some(Self {
            position: parse_position(x, y)?,
            visible: visible.unwrap_or(true),
            clock: ClockPreferences {
                twelve_hour: twelve_hour.unwrap_or_default(),
                show_seconds: show_seconds.unwrap_or_default(),
            },
            appearance,
            pomodoro_position: parse_position(pomodoro_x, pomodoro_y)?,
            telemetry_position: parse_position(telemetry_x, telemetry_y)?,
            telemetry_visible: telemetry_visible.unwrap_or(true),
            media_position: parse_position(media_x, media_y)?,
            media_visible: media_visible.unwrap_or(true),
            f1_position: parse_position(f1_x, f1_y)?,
            f1_visible: f1_visible.unwrap_or(true),
            launcher_position: parse_position(launcher_x, launcher_y)?,
            launcher_visible: launcher_visible.unwrap_or(true),
            shortcuts,
        })
    }
}

fn write_string(config: &mut String, key: &str, text: &str) {
    let _ = write!(config, "{key} = \"");
    for ch in text.chars() {
        match ch {
            '"' => config.push_str("\\\""),
            '\\' => config.push_str("\\\\"),
            '\t' => config.push_str("\\t"),
            ch => config.push(ch),
        }
    }
    config.push_str("\"\n");
}

fn shortcut_string(value: &str, limit: usize) -> Option<String> {
    let text = parse_string(value)?;
    (!text.trim().is_empty()
        && text.encode_utf16().count() <= limit
        && !text.chars().any(char::is_control))
    .then_some(text)
}

fn parse_position(x: Option<i32>, y: Option<i32>) -> Option<Option<Point>> {
    match (x, y) {
        (Some(x), Some(y)) => Some(Some(Point { x, y })),
        (None, None) => Some(None),
        _ => None,
    }
}

fn parse_string(value: &str) -> Option<String> {
    let mut chars = trim(value).chars();
    let quote = chars.next()?;
    if !matches!(quote, '"' | '\'') {
        return None;
    }
    let mut result = String::new();
    while let Some(ch) = chars.next() {
        if ch == quote {
            let rest = trim(chars.as_str());
            return (rest.is_empty() || rest.starts_with('#')).then_some(result);
        }
        let ch = if quote == '"' && ch == '\\' {
            match chars.next()? {
                '"' => '"',
                '\\' => '\\',
                't' => '\t',
                _ => return None,
            }
        } else {
            ch
        };
        if ch.is_control() && ch != '\t' {
            return None;
        }
        result.push(ch);
    }
    None
}

fn parse_color(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some([0, 2, 4].map(|offset| u8::from_str_radix(&hex[offset..offset + 2], 16).unwrap()))
}

pub fn default_rectangles<const N: usize>(
    area: Rect,
    sizes: [(i32, i32); N],
    inset: i32,
    gap: i32,
) -> [Rect; N] {
    let bottom = area.bottom - inset;
    let mut columns = [0usize; N];
    let mut tops = [0i32; N];
    let mut top = area.top + inset;
    let mut column = 0usize;
    let mut column_has_item = false;
    for (index, &(_, height)) in sizes.iter().enumerate() {
        if column_has_item && top + height > bottom {
            column += 1;
            top = area.top + inset;
        }
        columns[index] = column;
        tops[index] = top;
        top = top + height + gap;
        column_has_item = true;
    }
    let mut column_widths = [0i32; N];
    for (index, &(width, _)) in sizes.iter().enumerate() {
        let slot = &mut column_widths[columns[index]];
        *slot = (*slot).max(width);
    }
    let mut column_rights = [0i32; N];
    if N > 0 {
        column_rights[0] = area.right - inset;
        for index in 1..=column {
            column_rights[index] = column_rights[index - 1] - column_widths[index - 1] - gap;
        }
    }
    std::array::from_fn(|index| {
        let (width, height) = sizes[index];
        let column = columns[index];
        let column_left = column_rights[column] - column_widths[column];
        let left = column_left + (column_widths[column] - width) / 2;
        Rect {
            left,
            top: tops[index],
            right: left + width,
            bottom: tops[index] + height,
        }
    })
}

fn trim(value: &str) -> &str {
    value.trim_matches([' ', '\t'])
}

fn parse_coordinate(value: &str) -> Option<i32> {
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    value.parse().ok()
}

pub fn clamp_position(position: Point, area: &Rect, width: i32, height: i32) -> Point {
    Point {
        x: position
            .x
            .clamp(area.left, area.right.saturating_sub(width).max(area.left)),
        y: position
            .y
            .clamp(area.top, area.bottom.saturating_sub(height).max(area.top)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_launcher_slots_and_preserves_quoted_values() {
        let layout = Layout::parse(
            r#"
launcher_x = -335
launcher_y = 52
launcher_visible = false
launcher_1_label = "Notes"
launcher_1_target = 'C:\Dev Tools\notes.exe'
launcher_2_label = "Calendar"
launcher_2_target = "https://example.org/#today"
launcher_2_icon = false
launcher_4_label = ""
launcher_4_target = ''
"#,
        )
        .unwrap();
        assert_eq!(layout.launcher_position, Some(Point { x: -335, y: 52 }));
        assert!(!layout.launcher_visible);
        assert_eq!(layout.shortcuts[0].label.as_deref(), Some("Notes"));
        assert_eq!(
            layout.shortcuts[0].target.as_deref(),
            Some(r"C:\Dev Tools\notes.exe")
        );
        assert!(layout.shortcuts[0].icon);
        assert_eq!(
            layout.shortcuts[1].target.as_deref(),
            Some("https://example.org/#today")
        );
        assert!(!layout.shortcuts[1].icon);
        assert_eq!(layout.shortcuts[2], Shortcut::default());
        assert_eq!(layout.shortcuts[3], Shortcut::default());
        assert_eq!(Layout::parse(&layout.to_toml()), Some(layout));
    }

    #[test]
    fn rejects_bad_launcher_values_without_losing_other_settings() {
        let config = format!(
            "visible = false\nlauncher_1_label = \"Missing target\"\nlauncher_1_target = broken\nlauncher_2_label = \"{}\"\nlauncher_2_target = \"{}\"\nlauncher_3_label = 'Duplicate'\nlauncher_3_target = 'https://example.org'\nlauncher_3_target = 'https://example.com'\nlauncher_4_label = \"Bad\\tescape\"\n",
            "L".repeat(65),
            "T".repeat(2049),
        );
        let layout = Layout::parse(&config).unwrap();
        assert!(!layout.visible);
        assert_eq!(layout.shortcuts[0].label.as_deref(), Some("Missing target"));
        assert_eq!(layout.shortcuts[0].target, None);
        assert_eq!(layout.shortcuts[1], Shortcut::default());
        assert_eq!(layout.shortcuts[2].target, None);
        assert_eq!(layout.shortcuts[3].label, None);
    }

    #[test]
    fn parses_and_round_trips_saved_layout() {
        let layout = Layout {
            position: Some(Point { x: -1840, y: 72 }),
            visible: false,
            clock: ClockPreferences::default(),
            appearance: ClockAppearance::default(),
            pomodoro_position: None,
            telemetry_position: None,
            telemetry_visible: true,
            media_position: None,
            media_visible: true,
            f1_position: None,
            f1_visible: true,
            ..Layout::default()
        };
        assert_eq!(
            Layout::parse("# clock\r\n y = +72\r\nvisible = false\r\nx = -1840 # left monitor\r\n"),
            Some(layout.clone())
        );
        assert_eq!(Layout::parse(&layout.to_toml()), Some(layout.clone()));
        let customized = Layout {
            clock: ClockPreferences {
                twelve_hour: true,
                show_seconds: true,
            },
            appearance: ClockAppearance {
                tagline: Some(r##"Let's use "#tags" and \paths."##.into()),
                digit_color: Some([12, 34, 56]),
                date_color: Some([78, 90, 123]),
            },
            pomodoro_position: Some(Point { x: 54, y: 240 }),
            telemetry_position: Some(Point { x: 100, y: 356 }),
            telemetry_visible: false,
            media_position: Some(Point { x: 132, y: 40 }),
            media_visible: false,
            f1_position: Some(Point { x: 70, y: -265 }),
            f1_visible: false,
            ..layout
        };
        assert_eq!(Layout::parse(&customized.to_toml()), Some(customized));
    }

    #[test]
    fn rejects_corrupt_or_incomplete_layouts() {
        for input in [
            "x = 2",
            "x = 2\nx = 4\ny = 3\nvisible = true",
            "x = 2147483648\ny = 3\nvisible = true",
            "x = 02\ny = 3\nvisible = true",
            "x = 2\ny = 3\nvisible = \"true\"",
            "x = 2\ny = 3\nvisible = true\nbroken",
            "x = 2\ny = 3\nvisible = true\ntelemetry_x = 4",
            "x = 2\ny = 3\nvisible = true\nmedia_y = 4",
            "x = 2\ny = 3\nvisible = true\nf1_x = 4",
            "clock_digit_color = '#bad'",
            "clock_tagline = \"missing closing quote",
        ] {
            assert_eq!(Layout::parse(input), None, "{input:?}");
        }
    }

    #[test]
    fn ignores_unknown_keys_but_keeps_valid_known_values() {
        let layout = Layout::parse(
            "x = 10
y = 20
visible = false
future_feature = true
launcher_5_target = 'C:\\should-not-break.exe'
launcher_1_label = \"Notes\"
launcher_1_target = 'C:\\Tools\\notes.exe'
launcher_2_icon = maybe
",
        )
        .unwrap();
        assert_eq!(layout.position, Some(Point { x: 10, y: 20 }));
        assert!(!layout.visible);
        assert_eq!(layout.shortcuts[0].label.as_deref(), Some("Notes"));
        assert_eq!(
            layout.shortcuts[0].target.as_deref(),
            Some(r"C:\Tools\notes.exe")
        );
        assert!(!layout.shortcuts[1].icon);
        assert_eq!(layout.shortcuts[2], Shortcut::default());
    }

    #[test]
    fn clamps_to_the_work_area_and_preserves_an_in_bounds_position() {
        let area = Rect {
            left: -1920,
            top: -40,
            right: 0,
            bottom: 1040,
        };
        assert_eq!(
            clamp_position(Point { x: 900, y: 2000 }, &area, 208, 56),
            Point { x: -208, y: 984 }
        );
        assert_eq!(
            clamp_position(Point { x: -4000, y: -100 }, &area, 208, 56),
            Point { x: -1920, y: -40 }
        );
        let inside = Point { x: -800, y: 80 };
        assert_eq!(clamp_position(inside, &area, 208, 56), inside);
    }

    #[test]
    fn aligns_right_column_cards_and_centers_the_clock_in_the_column() {
        let area = Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let sizes = [
            (336, 192),
            (340, 142),
            (340, 162),
            (340, 168),
            (340, 164),
            (340, 160),
        ];
        let rects = default_rectangles(area, sizes, 24, 12);
        let right = area.right - 24;
        assert_eq!((rects[0].left, rects[0].right), (right - 338, right - 2));
        assert_eq!(rects[0].top, area.top + 24);
        for (index, rect) in rects.iter().enumerate().skip(1) {
            assert_eq!(rect.right - rect.left, 340);
            if index <= 4 {
                assert_eq!(rect.left, right - 340);
                assert_eq!(rect.right, right);
            }
        }
        for pair in rects[1..5].windows(2) {
            assert_eq!(pair[1].top, pair[0].bottom + 12);
        }
        assert_eq!((rects[5].left, rects[5].right), (1204, 1544));
        assert_eq!(rects[5].right, right - 340 - 12);
        assert!(rects.iter().all(|rect| rect.right <= area.right - 24));
    }

    #[test]
    fn anchors_an_oversize_widget_to_the_work_area_origin() {
        let area = Rect {
            left: 20,
            top: 30,
            right: 120,
            bottom: 60,
        };
        assert_eq!(
            clamp_position(Point { x: 90, y: 55 }, &area, 208, 56),
            Point { x: 20, y: 30 }
        );
    }
}

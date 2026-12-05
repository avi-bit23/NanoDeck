use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::{env, fs};

use crate::win32::{Point, Rect};

const MAX_CONFIG_BYTES: u64 = 4096;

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
        }
    }
}

impl Layout {
    pub fn positions(&mut self) -> [&mut Option<Point>; 4] {
        [
            &mut self.position,
            &mut self.pomodoro_position,
            &mut self.telemetry_position,
            &mut self.media_position,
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
            "visible = {}\nclock_12h = {}\nshow_seconds = {}\ntelemetry_visible = {}\nmedia_visible = {}\n",
            self.visible,
            self.clock.twelve_hour,
            self.clock.show_seconds,
            self.telemetry_visible,
            self.media_visible,
        );
        for (prefix, position) in [
            ("", self.position),
            ("pomodoro_", self.pomodoro_position),
            ("telemetry_", self.telemetry_position),
            ("media_", self.media_position),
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
            config.push_str("clock_tagline = \"");
            for ch in tagline.chars() {
                match ch {
                    '"' => config.push_str("\\\""),
                    '\\' => config.push_str("\\\\"),
                    '\t' => config.push_str("\\t"),
                    ch => config.push(ch),
                }
            }
            config.push_str("\"\n");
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
                _ => return None,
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
        })
    }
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
    let mut right = area.right - inset;
    let mut top = area.top + inset;
    let mut column_width = 0;
    sizes.map(|(width, height)| {
        if column_width > 0 && top + height > area.bottom {
            right -= column_width + gap;
            top = area.top + inset;
            column_width = 0;
        }
        let rect = Rect {
            left: right - width,
            top,
            right,
            bottom: top + height,
        };
        top = rect.bottom + gap;
        column_width = column_width.max(width);
        rect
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
    fn default_widget_rectangles_are_right_aligned_and_never_intersect() {
        for bottom in [700, 1050] {
            let area = Rect {
                left: -100,
                top: 10,
                right: 1200,
                bottom,
            };
            for telemetry_height in [126, 162] {
                let sizes = [(336, 192), (248, 142), (248, telemetry_height), (248, 118)];
                let rects = default_rectangles(area, sizes, 24, 12);
                for (index, rect) in rects.iter().enumerate() {
                    assert_eq!(rect.right, area.right - 24);
                    assert_eq!(rect.bottom - rect.top, sizes[index].1);
                    if index > 0 {
                        assert_eq!(rect.top - rects[index - 1].bottom, 12);
                    }
                    for other in &rects[..index] {
                        assert!(
                            rect.left >= other.right
                                || rect.right <= other.left
                                || rect.top >= other.bottom
                                || rect.bottom <= other.top
                        );
                    }
                }
            }
        }

        let area = Rect {
            left: 0,
            top: 0,
            right: 800,
            bottom: 500,
        };
        let sizes = [(336, 192), (248, 142), (248, 162), (248, 118)];
        let [clock, pomodoro, telemetry, media] = default_rectangles(area, sizes, 24, 12);
        assert_eq!(clock.left - telemetry.right, 12);
        assert_eq!(telemetry.top, clock.top);
        assert_eq!(pomodoro.top - clock.bottom, 12);
        assert_eq!(media.top - telemetry.bottom, 12);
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
            "clock_digit_color = '#bad'",
            "clock_tagline = \"missing closing quote",
        ] {
            assert_eq!(Layout::parse(input), None, "{input:?}");
        }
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

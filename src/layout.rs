use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::{env, fs};

use crate::win32::{Point, Rect};

const MAX_CONFIG_BYTES: u64 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub position: Point,
    pub visible: bool,
    pub clock: ClockPreferences,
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

impl Layout {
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

    pub fn save(self, path: &Path) -> io::Result<()> {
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

    fn to_toml(self) -> String {
        let mut config = format!(
            "x = {}\ny = {}\nvisible = {}\nclock_12h = {}\nshow_seconds = {}\ntelemetry_visible = {}\nmedia_visible = {}\n",
            self.position.x,
            self.position.y,
            self.visible,
            self.clock.twelve_hour,
            self.clock.show_seconds,
            self.telemetry_visible,
            self.media_visible,
        );
        if let Some(position) = self.telemetry_position {
            use std::fmt::Write as _;
            let _ = write!(
                config,
                "telemetry_x = {}\ntelemetry_y = {}\n",
                position.x, position.y
            );
        }
        if let Some(position) = self.media_position {
            use std::fmt::Write as _;
            let _ = write!(
                config,
                "media_x = {}\nmedia_y = {}\n",
                position.x, position.y
            );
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
        let mut telemetry_x = None;
        let mut telemetry_y = None;
        let mut telemetry_visible = None;
        let mut media_x = None;
        let mut media_y = None;
        let mut media_visible = None;
        for line in input.lines() {
            let line = trim(line.split_once('#').map_or(line, |(text, _)| text));
            if line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once('=')?;
            let value = trim(value);
            match trim(key) {
                "x" if x.is_none() => x = Some(parse_coordinate(value)?),
                "y" if y.is_none() => y = Some(parse_coordinate(value)?),
                "visible" if visible.is_none() => visible = Some(value.parse().ok()?),
                "clock_12h" if twelve_hour.is_none() => twelve_hour = Some(value.parse().ok()?),
                "show_seconds" if show_seconds.is_none() => {
                    show_seconds = Some(value.parse().ok()?)
                }
                "telemetry_x" if telemetry_x.is_none() => {
                    telemetry_x = Some(parse_coordinate(value)?)
                }
                "telemetry_y" if telemetry_y.is_none() => {
                    telemetry_y = Some(parse_coordinate(value)?)
                }
                "telemetry_visible" if telemetry_visible.is_none() => {
                    telemetry_visible = Some(value.parse().ok()?)
                }
                "media_x" if media_x.is_none() => media_x = Some(parse_coordinate(value)?),
                "media_y" if media_y.is_none() => media_y = Some(parse_coordinate(value)?),
                "media_visible" if media_visible.is_none() => {
                    media_visible = Some(value.parse().ok()?)
                }
                _ => return None,
            }
        }
        Some(Self {
            position: Point { x: x?, y: y? },
            visible: visible?,
            clock: ClockPreferences {
                twelve_hour: twelve_hour.unwrap_or_default(),
                show_seconds: show_seconds.unwrap_or_default(),
            },
            telemetry_position: match (telemetry_x, telemetry_y) {
                (Some(x), Some(y)) => Some(Point { x, y }),
                (None, None) => None,
                _ => return None,
            },
            telemetry_visible: telemetry_visible.unwrap_or(true),
            media_position: match (media_x, media_y) {
                (Some(x), Some(y)) => Some(Point { x, y }),
                (None, None) => None,
                _ => return None,
            },
            media_visible: media_visible.unwrap_or(true),
        })
    }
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
    fn parses_and_round_trips_saved_layout() {
        let layout = Layout {
            position: Point { x: -1840, y: 72 },
            visible: false,
            clock: ClockPreferences::default(),
            telemetry_position: None,
            telemetry_visible: true,
            media_position: None,
            media_visible: true,
        };
        assert_eq!(
            Layout::parse("# clock\r\n y = +72\r\nvisible = false\r\nx = -1840 # left monitor\r\n"),
            Some(layout)
        );
        assert_eq!(Layout::parse(&layout.to_toml()), Some(layout));
        let customized = Layout {
            clock: ClockPreferences {
                twelve_hour: true,
                show_seconds: true,
            },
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
            "",
            "x = 2\ny = 3",
            "x = 2\nx = 4\ny = 3\nvisible = true",
            "x = 2147483648\ny = 3\nvisible = true",
            "x = 02\ny = 3\nvisible = true",
            "x = 2\ny = 3\nvisible = \"true\"",
            "x = 2\ny = 3\nvisible = true\nbroken",
            "x = 2\ny = 3\nvisible = true\ntelemetry_x = 4",
            "x = 2\ny = 3\nvisible = true\nmedia_y = 4",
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

use std::error::Error;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const URL: &str = "https://api.jolpi.ca/ergast/f1/current/next.json";
const MAX_BYTES: u64 = 64 * 1024;
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
pub const FAILURE_BACKOFF: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionKind {
    Practice1,
    Practice2,
    Practice3,
    SprintQualifying,
    Sprint,
    Qualifying,
    Race,
}

impl SessionKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Practice1 => "Practice 1",
            Self::Practice2 => "Practice 2",
            Self::Practice3 => "Practice 3",
            Self::SprintQualifying => "Sprint Qualifying",
            Self::Sprint => "Sprint",
            Self::Qualifying => "Qualifying",
            Self::Race => "Race",
        }
    }

    fn estimated_duration(self) -> u64 {
        match self {
            Self::Practice1 | Self::Practice2 | Self::Practice3 | Self::Qualifying => 60 * 60,
            Self::SprintQualifying | Self::Sprint => 30 * 60,
            Self::Race => 2 * 60 * 60,
        }
    }
}

const SESSION_FIELDS: [(&str, SessionKind); 8] = [
    ("FirstPractice", SessionKind::Practice1),
    ("SecondPractice", SessionKind::Practice2),
    ("ThirdPractice", SessionKind::Practice3),
    ("SprintQualifying", SessionKind::SprintQualifying),
    ("SprintShootout", SessionKind::SprintQualifying),
    ("Sprint", SessionKind::Sprint),
    ("Qualifying", SessionKind::Qualifying),
    ("Race", SessionKind::Race),
];

#[derive(Debug, PartialEq, Eq)]
struct Session {
    kind: SessionKind,
    starts_at: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Weekend {
    pub grand_prix: String,
    pub circuit: String,
    pub country: String,
    sessions: Vec<Session>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Schedule {
    pub weekend: Option<Weekend>,
    pub updated_at: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Countdown {
    Upcoming(SessionKind, u64),
    Live(SessionKind),
    MissingTime,
    WeekendFinished,
    SeasonOver,
}

impl Schedule {
    pub fn countdown(&self, now: u64) -> Countdown {
        let Some(weekend) = &self.weekend else {
            return Countdown::SeasonOver;
        };
        let timed = || {
            weekend
                .sessions
                .iter()
                .filter_map(|session| Some((session.starts_at?, session.kind)))
        };
        if let Some((_, kind)) = timed()
            .filter(|&(start, kind)| now >= start && now - start < kind.estimated_duration())
            .max_by_key(|&(start, _)| start)
        {
            return Countdown::Live(kind);
        }
        if let Some((start, kind)) = timed()
            .filter(|&(start, _)| start > now)
            .min_by_key(|&(start, _)| start)
        {
            return Countdown::Upcoming(kind, (start - now).div_ceil(60));
        }
        if weekend
            .sessions
            .iter()
            .any(|session| session.starts_at.is_none())
        {
            Countdown::MissingTime
        } else {
            Countdown::WeekendFinished
        }
    }

    pub fn age(&self, now: u64) -> Duration {
        Duration::from_secs(now.saturating_sub(self.updated_at))
    }

    pub fn load(path: &Path) -> Option<Self> {
        let mut bytes = Vec::new();
        fs::File::open(path)
            .ok()?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_BYTES {
            return None;
        }
        Self::from_cache(&serde_json::from_slice(&bytes).ok()?)
    }

    fn from_cache(value: &Value) -> Option<Self> {
        let updated_at = value.get("updated_at")?.as_u64()?;
        let weekend = value.get("weekend")?;
        let weekend = if weekend.is_null() {
            None
        } else {
            let sessions = weekend.get("sessions")?.as_array()?;
            if sessions.is_empty() || sessions.len() > SESSION_FIELDS.len() {
                return None;
            }
            let sessions = sessions
                .iter()
                .map(|session| {
                    let name = label(session.get("kind")?)?;
                    let kind = SESSION_FIELDS
                        .iter()
                        .map(|&(_, kind)| kind)
                        .find(|kind| kind.name() == name)?;
                    let start = session.get("starts_at")?;
                    let starts_at = if start.is_null() {
                        None
                    } else {
                        Some(start.as_u64()?)
                    };
                    Some(Session { kind, starts_at })
                })
                .collect::<Option<_>>()?;
            Some(Weekend {
                grand_prix: label(&weekend["grand_prix"])?.into(),
                circuit: label(&weekend["circuit"])?.into(),
                country: label(&weekend["country"])?.into(),
                sessions,
            })
        };
        Some(Self {
            updated_at,
            weekend,
        })
    }

    fn cache_value(&self) -> Value {
        let weekend = self.weekend.as_ref().map(|weekend| {
            let sessions: Vec<_> = weekend
                .sessions
                .iter()
                .map(|session| {
                    json!({
                        "kind": session.kind.name(),
                        "starts_at": session.starts_at,
                    })
                })
                .collect();
            json!({
                "grand_prix": weekend.grand_prix,
                "circuit": weekend.circuit,
                "country": weekend.country,
                "sessions": sessions,
            })
        });
        json!({ "updated_at": self.updated_at, "weekend": weekend })
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = fs::write(&temporary, serde_json::to_vec(&self.cache_value())?)
            .and_then(|()| fs::rename(&temporary, path));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

pub fn now() -> u64 {
    SystemTime::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs()
}

pub fn fetch() -> Result<Schedule, Box<dyn Error>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .max_redirects(0)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent();
    let mut response = agent
        .get(URL)
        .header(
            "User-Agent",
            concat!(
                "NanoDeck/",
                env!("CARGO_PKG_VERSION"),
                " (F1 desktop countdown)"
            ),
        )
        .call()?;
    if !response.status().is_success() {
        return Err(io::Error::other(format!(
            "unexpected Jolpica HTTP status {}",
            response.status()
        ))
        .into());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()?;
    parse_schedule(&serde_json::from_slice(&bytes)?, now()).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "invalid Jolpica schedule").into()
    })
}

fn parse_schedule(value: &Value, updated_at: u64) -> Option<Schedule> {
    let races = value.pointer("/MRData/RaceTable/Races")?.as_array()?;
    let weekend = match races.as_slice() {
        [] => None,
        [race] => {
            let mut sessions = Vec::new();
            for (field, kind) in SESSION_FIELDS {
                let details = if kind == SessionKind::Race {
                    race
                } else if let Some(details) = race.get(field).filter(|details| !details.is_null()) {
                    details
                } else {
                    continue;
                };
                if sessions
                    .iter()
                    .any(|session: &Session| session.kind == kind)
                {
                    continue;
                }
                let date = details.get("date")?.as_str()?;
                let starts_at = match details.get("time") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(time)) if time.is_empty() => None,
                    Some(time) => Some(utc_timestamp(date, time.as_str()?)?),
                };
                sessions.push(Session { kind, starts_at });
            }
            Some(Weekend {
                grand_prix: label(&race["raceName"])?.into(),
                circuit: label(race.pointer("/Circuit/circuitName")?)?.into(),
                country: label(race.pointer("/Circuit/Location/country")?)?.into(),
                sessions,
            })
        }
        _ => return None,
    };
    Some(Schedule {
        updated_at,
        weekend,
    })
}

fn label(value: &Value) -> Option<&str> {
    let text = value.as_str()?.trim();
    (!text.is_empty() && text.len() <= 256 && !text.chars().any(char::is_control)).then_some(text)
}

fn utc_timestamp(date: &str, time: &str) -> Option<u64> {
    fn number(bytes: &[u8]) -> Option<u64> {
        bytes.iter().try_fold(0, |value, &digit| {
            digit
                .is_ascii_digit()
                .then(|| value * 10 + u64::from(digit - b'0'))
        })
    }
    let [year @ .., b'-', m1, m2, b'-', d1, d2] = date.as_bytes() else {
        return None;
    };
    let &[h1, h2, b':', n1, n2, b':', s1, s2, b'Z'] = time.as_bytes() else {
        return None;
    };
    if year.len() != 4 {
        return None;
    }
    let year = number(year)?;
    let month = number(&[*m1, *m2])?;
    let day = number(&[*d1, *d2])?;
    let hour = number(&[h1, h2])?;
    let minute = number(&[n1, n2])?;
    let second = number(&[s1, s2])?;
    if year < 1970 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let leap_days = |year: u64| year / 4 - year / 100 + year / 400;
    let leap = leap_days(year) - leap_days(year - 1);
    let month_lengths = [31, 28 + leap, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let month = month as usize - 1;
    if day == 0 || day > month_lengths[month] {
        return None;
    }
    let days = (year - 1970) * 365 + leap_days(year - 1) - leap_days(1969)
        + month_lengths[..month].iter().sum::<u64>()
        + day
        - 1;
    Some(days * 86400 + hour * 3600 + minute * 60 + second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(races: Value) -> Value {
        json!({ "MRData": { "RaceTable": { "Races": races } } })
    }

    fn weekend() -> Value {
        json!({
            "raceName": "Abu Dhabi Grand Prix",
            "Circuit": { "circuitName": "Yas Marina Circuit", "Location": { "country": "UAE" } },
            "date": "2026-12-06",
            "time": "13:00:00Z",
            "Qualifying": { "date": "2026-12-05", "time": "14:00:00Z" },
            "FirstPractice": { "date": "2026-12-04", "time": "09:30:00Z" }
        })
    }

    #[test]
    fn parses_utc_and_rejects_invalid_dates() {
        assert_eq!(utc_timestamp("1970-01-01", "00:00:00Z"), Some(0));
        assert_eq!(
            utc_timestamp("2026-12-06", "13:00:00Z"),
            Some(1_796_562_000)
        );
        assert_eq!(utc_timestamp("2000-02-29", "00:00:00Z"), Some(951_782_400));
        assert_eq!(utc_timestamp("2100-02-29", "00:00:00Z"), None);
        assert_eq!(utc_timestamp("2026-12-06", "24:00:00Z"), None);
        assert_eq!(utc_timestamp("2026-12-06", "13:00:00"), None);
    }

    #[test]
    fn counts_down_then_advances_after_the_live_session() {
        let schedule = parse_schedule(&next(json!([weekend()])), 0).unwrap();
        let qualifying = utc_timestamp("2026-12-05", "14:00:00Z").unwrap();
        let race = utc_timestamp("2026-12-06", "13:00:00Z").unwrap();
        assert_eq!(
            schedule.countdown(qualifying - 3661),
            Countdown::Upcoming(SessionKind::Qualifying, 62)
        );
        assert_eq!(
            schedule.countdown(qualifying - 1),
            Countdown::Upcoming(SessionKind::Qualifying, 1)
        );
        assert_eq!(
            schedule.countdown(qualifying),
            Countdown::Live(SessionKind::Qualifying)
        );
        assert_eq!(
            schedule.countdown(qualifying + 3599),
            Countdown::Live(SessionKind::Qualifying)
        );
        assert_eq!(
            schedule.countdown(qualifying + 3600),
            Countdown::Upcoming(SessionKind::Race, 22 * 60)
        );
        assert_eq!(schedule.countdown(race + 7200), Countdown::WeekendFinished);
    }

    #[test]
    fn distinguishes_missing_time_season_end_and_malformed_input() {
        let mut untimed = weekend();
        untimed.as_object_mut().unwrap().remove("time");
        let schedule = parse_schedule(&next(json!([untimed])), 0).unwrap();
        assert_eq!(schedule.countdown(1_796_562_000), Countdown::MissingTime);
        let season_over = parse_schedule(&next(json!([])), 0).unwrap();
        assert_eq!(season_over.countdown(1_796_562_000), Countdown::SeasonOver);
        assert!(parse_schedule(&json!({ "MRData": {} }), 0).is_none());
        let mut malformed = weekend();
        malformed["time"] = json!("24:00:00Z");
        assert!(parse_schedule(&next(json!([malformed])), 0).is_none());
    }

    #[test]
    fn stores_normalized_schedule_and_refresh_time_in_cache() {
        let schedule = parse_schedule(&next(json!([weekend()])), 42).unwrap();
        let cached = Schedule::from_cache(&schedule.cache_value()).unwrap();
        assert_eq!(cached, schedule);
        assert_eq!(cached.age(102), Duration::from_secs(60));
        assert!(Schedule::from_cache(&json!({ "updated_at": 42 })).is_none());
    }
}

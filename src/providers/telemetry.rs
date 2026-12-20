use std::time::{Duration, Instant};

use sysinfo::{MemoryRefreshKind, System};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const HIGH_LOAD: f64 = 85.0;
const BYTES_PER_TENTH_GB: f64 = 100_000_000.0;
const BATTERY_LOW: u8 = 2;
const BATTERY_CRITICAL: u8 = 4;
const NO_BATTERY: u8 = 128;
const AC_ONLINE: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub percent: u8,
    pub warning: bool,
    pub charging: bool,
}

impl Level {
    fn utilization(percent: f64) -> Self {
        let percent = percent.clamp(0.0, 100.0);
        Self {
            percent: percent.round() as u8,
            warning: percent > HIGH_LOAD,
            charging: false,
        }
    }

    pub fn label(self) -> String {
        format!("{}%", self.percent)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    used_tenths: u64,
    total_tenths: u64,
    pub level: Level,
}

impl Memory {
    fn from_bytes(used: u64, total: u64) -> Option<Self> {
        if total == 0 {
            return None;
        }
        let used = used.min(total);
        let tenths = |bytes| (bytes as f64 / BYTES_PER_TENTH_GB).round() as u64;
        Some(Self {
            used_tenths: tenths(used),
            total_tenths: tenths(total),
            level: Level::utilization(100.0 * used as f64 / total as f64),
        })
    }

    pub fn label(self) -> String {
        let (used, total) = (self.used_tenths, self.total_tenths);
        format!(
            "{}.{}/{}.{} GB",
            used / 10,
            used % 10,
            total / 10,
            total % 10
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub cpu: Option<Level>,
    pub memory: Option<Memory>,
    pub battery: Option<Level>,
}

pub struct Telemetry {
    system: System,
    last_refresh: Option<Instant>,
}

impl Telemetry {
    pub fn new() -> Self {
        Self {
            system: System::new(),
            last_refresh: None,
        }
    }

    pub fn poll(&mut self, now: Instant) -> Option<Snapshot> {
        let primed = if let Some(last) = self.last_refresh {
            if now.duration_since(last) < POLL_INTERVAL {
                return None;
            }
            true
        } else {
            false
        };
        self.last_refresh = Some(now);
        self.system.refresh_cpu_usage();
        self.system
            .refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        Some(Snapshot {
            cpu: primed.then(|| Level::utilization(f64::from(self.system.global_cpu_usage()))),
            memory: Memory::from_bytes(self.system.used_memory(), self.system.total_memory()),
            battery: read_battery(),
        })
    }

    pub fn next_delay_ms(&self, now: Instant) -> u32 {
        let remaining = self.last_refresh.map_or(Duration::ZERO, |last| {
            POLL_INTERVAL.saturating_sub(now.duration_since(last))
        });
        remaining.as_nanos().div_ceil(1_000_000) as u32
    }
}

pub(crate) fn read_battery() -> Option<Level> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is writable storage for the SYSTEM_POWER_STATUS output.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    battery_level(
        status.BatteryFlag,
        status.BatteryLifePercent,
        status.ACLineStatus,
    )
}

fn battery_level(flags: u8, percent: u8, ac_line_status: u8) -> Option<Level> {
    (flags & NO_BATTERY == 0 && percent <= 100).then_some(Level {
        percent,
        warning: flags & (BATTERY_LOW | BATTERY_CRITICAL) != 0,
        charging: ac_line_status == AC_ONLINE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_clamps_rounds_and_warns_strictly_above_85() {
        for (input, percent, warning) in [
            (-1.0, 0, false),
            (84.6, 85, false),
            (85.0, 85, false),
            (85.1, 85, true),
            (86.0, 86, true),
            (110.0, 100, true),
        ] {
            let level = Level::utilization(input);
            assert_eq!(
                level,
                Level {
                    percent,
                    warning,
                    charging: false,
                }
            );
            assert_eq!(level.label(), format!("{percent}%"));
        }
    }

    #[test]
    fn formats_ram_with_one_decimal_and_clamps_usage() {
        let ram = Memory::from_bytes(8_749_000_000, 16_000_000_000).unwrap();
        assert_eq!(ram.label(), "8.7/16.0 GB");
        assert_eq!(ram.level.percent, 55);
        assert_eq!(Memory::from_bytes(9, 2).unwrap().level.percent, 100);
        assert!(Memory::from_bytes(0, 0).is_none());
    }

    #[test]
    fn battery_rejects_unknown_and_marks_windows_low_or_critical() {
        assert!(battery_level(NO_BATTERY | BATTERY_LOW, 0, AC_ONLINE).is_none());
        assert!(battery_level(255, 50, AC_ONLINE).is_none());
        assert!(battery_level(0, 255, AC_ONLINE).is_none());
        assert!(battery_level(BATTERY_LOW | 8, 30, 0).unwrap().warning);
        assert!(battery_level(BATTERY_CRITICAL, 0, 0).unwrap().warning);
        assert!(!battery_level(1, 100, 0).unwrap().warning);
        assert!(battery_level(1, 100, AC_ONLINE).unwrap().charging);
        assert!(!battery_level(1, 100, 0).unwrap().charging);
        assert!(!battery_level(1, 100, 255).unwrap().charging);
    }

    #[test]
    fn cpu_warms_up_and_polling_waits_for_the_next_interval() {
        let mut telemetry = Telemetry::new();
        let now = Instant::now();
        let first = telemetry.poll(now).unwrap();
        assert!(first.cpu.is_none());
        assert!(first.memory.is_some());
        assert!(telemetry.poll(now + Duration::from_secs(1)).is_none());
        assert_eq!(telemetry.next_delay_ms(now + Duration::from_secs(1)), 1000);
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
        assert!(telemetry.poll(now + POLL_INTERVAL).unwrap().cpu.is_some());
        assert!(Telemetry::new().poll(Instant::now()).unwrap().cpu.is_none());
    }
}

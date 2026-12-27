//! Room light: where the number comes from, and what it means for the page.

use std::{process::Command, time::Duration};

use crate::data::{ClockPoint, LightLevel, LightTable};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Sensor,
    Clock,
}

#[derive(Clone, Copy, Debug)]
pub struct Reading {
    pub lux: f32,
    pub source: Source,
}

#[derive(Default)]
pub struct LightState {
    pub reading: Option<Reading>,
    /// Smoothed lux.
    pub lux: f32,
    pub level: Option<String>,
    /// Backlight before we touched it, to put back on exit.
    pub backlight_before: Option<f32>,
}

/// Feed one reading in. Returns the level only when it changes.
pub fn step<'t>(table: &'t LightTable, state: &mut LightState, r: Reading) -> Option<&'t LightLevel> {
    // Eyes respond to ratios of light, so smooth in log space.
    let same_source = state.reading.is_some_and(|p| p.source == r.source);
    state.lux = if same_source && r.source == Source::Sensor {
        let (old, new) = (state.lux.max(0.1).ln(), r.lux.max(0.1).ln());
        (old + (new - old) * 0.35).exp()
    } else {
        r.lux
    };
    state.reading = Some(r);

    let pick = |lux: f32| table.row.iter().position(|l| lux <= l.max_lux).unwrap_or(table.row.len() - 1);
    let next = pick(state.lux);
    if let Some(current) = table.row.iter().position(|l| Some(&l.id) == state.level.as_ref()) {
        if next == current {
            return None;
        }
        // Require the light to be clearly past the boundary.
        let nudged = if next > current {
            state.lux / (1.0 + table.hysteresis)
        } else {
            state.lux * (1.0 + table.hysteresis)
        };
        if pick(nudged) == current {
            return None;
        }
    }
    state.level = Some(table.row[next].id.clone());
    Some(&table.row[next])
}

pub fn clock_lux(points: &[ClockPoint], hour: f32) -> f32 {
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if hour >= a.hour && hour <= b.hour && b.hour > a.hour {
            let t = (hour - a.hour) / (b.hour - a.hour);
            return a.lux + (b.lux - a.lux) * t;
        }
    }
    points.last().map_or(300.0, |p| p.lux)
}

/// Report readings forever: from the light sensor if there is one, otherwise
/// from the clock table. Stops when `send` returns false.
pub fn watch(clock: Vec<ClockPoint>, send: impl Fn(Reading) -> bool) {
    let mut last_clock = f32::NAN;
    loop {
        let (reading, wait) = match sensor_lux() {
            Some(lux) => (Some(Reading { lux, source: Source::Sensor }), 2),
            None => {
                let now = jiff::ZonedDateTime::now();
                let lux = clock_lux(&clock, now.hour() as f32 + now.minute() as f32 / 60.0);
                let changed = lux != last_clock;
                last_clock = lux;
                (changed.then_some(Reading { lux, source: Source::Clock }), 30)
            }
        };
        if let Some(r) = reading
            && !send(r)
        {
            return;
        }
        std::thread::sleep(Duration::from_secs(wait));
    }
}

#[cfg(target_os = "linux")]
fn sensor_lux() -> Option<f32> {
    let number = |p: std::path::PathBuf| -> Option<f32> {
        std::fs::read_to_string(p).ok()?.trim().parse().ok()
    };
    for dev in std::fs::read_dir("/sys/bus/iio/devices").ok()?.flatten() {
        let dir = dev.path();
        if let Some(lux) = number(dir.join("in_illuminance_input")) {
            return Some(lux);
        }
        for (raw, scale) in [
            ("in_illuminance_raw", "in_illuminance_scale"),
            ("in_illuminance0_raw", "in_illuminance0_scale"),
        ] {
            if let Some(v) = number(dir.join(raw)) {
                return Some(v * number(dir.join(scale)).unwrap_or(1.0));
            }
        }
    }
    None
}

#[cfg(windows)]
fn sensor_lux() -> Option<f32> {
    use windows::Devices::Sensors::LightSensor;
    let reading = LightSensor::GetDefault().ok()?.GetCurrentReading().ok()?;
    reading.IlluminanceInLux().ok()
}

#[cfg(not(any(target_os = "linux", windows)))]
fn sensor_lux() -> Option<f32> {
    None
}

#[cfg(target_os = "linux")]
fn backlight_device() -> Result<(String, f32, f32), String> {
    let none = || "This computer has no adjustable built-in screen".to_owned();
    let dir = std::fs::read_dir("/sys/class/backlight").map_err(|_| none())?;
    let dev = dir.flatten().next().ok_or_else(none)?;
    let number = |f: &str| -> Option<f32> {
        std::fs::read_to_string(dev.path().join(f)).ok()?.trim().parse().ok()
    };
    let (now, max) = (number("brightness").ok_or_else(none)?, number("max_brightness").ok_or_else(none)?);
    Ok((dev.file_name().to_string_lossy().into_owned(), now, max))
}

/// Screen brightness from 0 to 1.
#[cfg(target_os = "linux")]
pub fn backlight() -> Result<f32, String> {
    backlight_device().map(|(_, now, max)| now / max)
}

/// Ask logind, which lets the person at the screen change it without root.
#[cfg(target_os = "linux")]
pub fn set_backlight(level: f32) -> Result<(), String> {
    let (name, _, max) = backlight_device()?;
    let value = ((level.clamp(0.05, 1.0) * max).round() as u32).to_string();
    run(Command::new("busctl").args([
        "call",
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
        "SetBrightness",
        "ssu",
        "backlight",
        &name,
        &value,
    ]))
    .map(drop)
}

#[cfg(windows)]
fn powershell(script: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    run(Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW))
}

#[cfg(windows)]
pub fn backlight() -> Result<f32, String> {
    let out = powershell(
        "$ErrorActionPreference='Stop'; (Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness | Select-Object -First 1).CurrentBrightness",
    )?;
    out.trim()
        .parse::<f32>()
        .map(|v| v / 100.0)
        .map_err(|_| "This computer has no adjustable built-in screen".into())
}

#[cfg(windows)]
pub fn set_backlight(level: f32) -> Result<(), String> {
    let percent = (level.clamp(0.05, 1.0) * 100.0).round() as u32;
    powershell(&format!(
        "$ErrorActionPreference='Stop'; $m = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods | Select-Object -First 1; Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{Timeout=[uint32]0; Brightness=[byte]{percent}}} | Out-Null"
    ))
    .map(drop)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn backlight() -> Result<f32, String> {
    Err("Changing screen brightness is not supported on this system".into())
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn set_backlight(_: f32) -> Result<(), String> {
    backlight().map(drop)
}

#[allow(dead_code)]
fn run(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.output().map_err(|e| format!("Could not change screen brightness: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("Could not change screen brightness: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

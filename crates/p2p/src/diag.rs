//! A small local log of how connections start and end. It never leaves the device.
//! Do not write addresses, keys, passwords or invite codes to it.

use std::io::Write;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: u64 = 512 * 1024;
static FILE: Mutex<()> = Mutex::new(());

/// Appends one line to `connection.log` in the FastDesk data directory.
pub fn note(line: &str) {
    let Some(path) = crate::tunnel::diag_dir().map(|d| d.join("connection.log")) else { return };
    let _guard = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LIMIT) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let _ = writeln!(file, "{} {}", stamp(now.as_millis() as u64), line.replace('\n', " "));
    }
}

/// UTC, for example 2026-12-23T04:40:16.881Z.
fn stamp(ms: u64) -> String {
    let (days, secs) = ((ms / 86_400_000) as i64, ms / 1000 % 86_400);
    // Days to a civil date, from Howard Hinnant's date algorithms.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", secs / 3600, secs / 60 % 60, secs % 60, ms % 1000)
}

#[cfg(test)]
mod tests {
    #[test]
    fn stamps_are_utc() {
        assert_eq!(super::stamp(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(super::stamp(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(super::stamp(1_798_000_816_881), "2026-12-23T04:40:16.881Z");
    }
}

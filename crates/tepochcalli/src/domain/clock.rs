//! Minimum UTC clock, without date dependencies
//! (`chrono`/`time`).
//!
//! A single source for the wizard clock: each layer formats its own (the
//! trail `HH:MM:SS.mmm`, the backup `YYYYMMDDTHHMMSSZ`). No `LocalTime`
//! (avoid the `unsound_local_offset` from the `time` crate).

use std::time::{SystemTime, UNIX_EPOCH};

/// Now in Unix seconds and milliseconds; `(0, 0)` if the clock is not
/// present.
#[must_use]
pub fn unix_now() -> (u64, u32) {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| (elapsed.as_secs(), elapsed.subsec_millis()))
        .unwrap_or_default()
}

/// Unix Seconds → `(hours, minutes, seconds, milliseconds)` UTC of the
/// day.
#[must_use]
pub fn hms_millis(unix_secs: u64, subsec_millis: u32) -> (u64, u64, u64, u32) {
    let day = unix_secs % 86_400;
    (day / 3_600, (day / 60) % 60, day % 60, subsec_millis % 1000)
}

/// Unix seconds → Gregorian `(year, month, day)` (Hinnant civil algorithm).
#[must_use]
pub fn civil_date(unix_secs: u64) -> (i64, u32, u32) {
    civil_from_days((unix_secs / 86_400) as i64)
}

/// Unix days → (year, month, day) Gregorian (Hinnant civil algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

#[cfg(test)]
mod tests {
    use super::{civil_date, hms_millis, unix_now};

    #[test]
    fn la_hora_es_utc_y_sin_zona() {
        assert_eq!(hms_millis(0, 0), (0, 0, 0, 0));
        assert_eq!(hms_millis(45_296, 789), (12, 34, 56, 789));
        assert_eq!(hms_millis(86_400 + 1, 7), (0, 0, 1, 7));
    }

    #[test]
    fn la_fecha_civil_sigue_el_calendario_gregoriano() {
        // 1970-01-01 y 2024-02-29 (bisiesto) medidos desde el epoch.
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(1_709_164_800), (2024, 2, 29));
    }

    #[test]
    fn el_reloj_nunca_paniquea() {
        let (secs, millis) = unix_now();
        assert!(millis < 1000, "milisegundos fuera de rango: {millis}");
        assert!(secs > 1_600_000_000, "epoch anterior a 2020: {secs}");
    }
}

//! The wall clock and the player's time zone: natively the C library's (`localtime_r`,
//! mingw's `_localtime64_s`), on the web the browser's (`js_sys::Date`), no time zone
//! crate. Used by the church bells and the ECU logs' dates.

/// Seconds since 1970 (UTC), if the clock can be read.
pub fn now() -> Option<f64> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(js_sys::Date::now() / 1000.0)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?;
        Some(since.as_secs_f64())
    }
}

/// How far the local time is ahead of UTC (s) at `time` (seconds since 1970), daylight
/// saving included; `None` if there's no time zone to be had.
pub fn offset(time: i64) -> Option<i64> {
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(time as f64 * 1000.0));
        // (Minutes behind: UTC less local.)
        let behind = date.get_timezone_offset();
        behind.is_finite().then(|| -(behind * 60.0).round() as i64)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let (year, month, day, of_day) = local_date(time)?;
        Some(days_from_civil(year, month, day) * 86_400 + of_day - time)
    }
}

/// A day (since 1970) as its year, month (1 to 12) and day of the month (Howard Hinnant's
/// algorithm).
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// The day (since 1970) of a year, month (1 to 12) and day of the month.
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Room for a C library's `struct tm` (under 64 bytes everywhere), of which only the first
/// six fields are read: second, minute, hour, day of the month, month (from 0), year (from
/// 1900), the same everywhere.
#[cfg(any(unix, windows))]
#[repr(C, align(8))]
struct Tm([i32; 32]);

/// The local year, month, day and second of the day at `time` (seconds since 1970).
#[cfg(any(unix, windows))]
fn local_date(time: i64) -> Option<(i64, i64, i64, i64)> {
    let tm = local_tm(time)?;
    let [second, minute, hour, day, month, year] = [0, 1, 2, 3, 4, 5].map(|i| i64::from(tm.0[i]));
    Some((
        year + 1900,
        month + 1,
        day,
        hour * 3600 + minute * 60 + second,
    ))
}

#[cfg(not(any(unix, windows, target_arch = "wasm32")))]
fn local_date(_time: i64) -> Option<(i64, i64, i64, i64)> {
    None
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
fn local_tm(time: i64) -> Option<Tm> {
    unsafe extern "C" {
        fn localtime_r(time: *const i64, tm: *mut Tm) -> *mut Tm;
    }
    let mut tm = Tm([0; 32]);
    // SAFETY: localtime_r reads the time and writes a `struct tm` into `tm`, which has
    // room and alignment for it, nothing else.
    let done = unsafe { localtime_r(&time, &mut tm) };
    (!done.is_null()).then_some(tm)
}

#[cfg(windows)]
fn local_tm(time: i64) -> Option<Tm> {
    unsafe extern "C" {
        fn _localtime64_s(tm: *mut Tm, time: *const i64) -> i32;
    }
    let mut tm = Tm([0; 32]);
    // SAFETY: as localtime_r: it writes a `struct tm` (36 bytes) into `tm`.
    let failed = unsafe { _localtime64_s(&mut tm, &time) };
    (failed == 0).then_some(tm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_dates_round_trip() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_513), (2026, 3, 1));
        for days in [-800_000, -1, 0, 59, 11_016, 20_512, 20_513, 400_000] {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days);
        }
    }

    #[test]
    fn the_local_offset_is_within_a_day() {
        let now = now().unwrap() as i64;
        let offset = offset(now).unwrap();
        assert!(offset.abs() <= 14 * 3600 && offset % 60 == 0, "{offset}");
    }
}

//! Text for the columns of the table: sizes, dates and kinds. The wording comes from the
//! catalogs; only numbers and units are made here.

use std::time::{SystemTime, UNIX_EPOCH};

use kit_app::{t, tf};
use kit_fs::{Kind, Link, Row};

/// `0 B`, `1.5 KiB`, `12 MiB`: powers of 1024, one decimal below 10.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = UNITS[0];
    for next in &UNITS[1..] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    if value < 10.0 {
        format!("{value:.1} {unit}")
    } else {
        format!("{value:.0} {unit}")
    }
}

/// The date and time of a change in the time zone of the system, in the form of the language
/// (the catalog key `table.date_format`).
pub fn date_text(time: SystemTime) -> String {
    local_time(time).map_or_else(String::new, |(civil, _)| {
        format_civil(&civil, t("table.date_format"))
    })
}

/// The date and time of a deletion (local time, as the trash writes it), in the form of the
/// language.
pub fn deleted_text(date: &kit_fs::trash::DeletionDate) -> String {
    let civil = Civil {
        year: i64::from(date.year),
        month: u32::from(date.month),
        day: u32::from(date.day),
        hour: u32::from(date.hour),
        minute: u32::from(date.minute),
    };
    format_civil(&civil, t("table.date_format"))
}

/// A date and a time of day as people read them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Civil {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

/// Fills `%Y %m %d %H %M` (and `%%`) of a format; anything else stays as it is.
pub(crate) fn format_civil(c: &Civil, format: &str) -> String {
    let mut out = String::with_capacity(format.len() + 8);
    let mut chars = format.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('Y') => out.push_str(&format!("{:04}", c.year)),
            Some('m') => out.push_str(&format!("{:02}", c.month)),
            Some('d') => out.push_str(&format!("{:02}", c.day)),
            Some('H') => out.push_str(&format!("{:02}", c.hour)),
            Some('M') => out.push_str(&format!("{:02}", c.minute)),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// The civil date and time for a number of days since 1970-01-01 and seconds into the day
/// (proleptic Gregorian calendar; the algorithm of Howard Hinnant).
#[cfg(test)]
pub(crate) fn civil_from_unix(seconds: i64) -> Civil {
    let days = seconds.div_euclid(86_400);
    let in_day = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    Civil {
        year,
        month,
        day,
        hour: (in_day / 3_600) as u32,
        minute: (in_day % 3_600 / 60) as u32,
    }
}

/// Seconds since 1970-01-01 UTC (negative before).
fn unix_seconds(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).ok(),
        Err(before) => i64::try_from(before.duration().as_secs()).ok().map(|s| -s),
    }
}

/// The local time of an instant and its offset to UTC in seconds, as the system has the time
/// zone (with summer time). `None` if the system cannot say.
///
/// This holds the only `unsafe` code of the kit. It is one call into the C library, because the
/// time zone of the system cannot be had from the standard library, and a library for it
/// (`jiff`, `chrono`) would bring far more than this one conversion.
pub(crate) fn local_time(time: SystemTime) -> Option<(Civil, i64)> {
    let seconds = unix_seconds(time)?;
    let t = libc::time_t::try_from(seconds).ok()?;
    // SAFETY: `libc::tm` consists of integers and one pointer, for which all-zero bytes are a
    // valid value (a null pointer). `localtime_r` gets a valid pointer to `t` and one to `tm`
    // that nothing else uses during the call; it writes only into `tm`, keeps no pointer to
    // either, and is safe to call from several threads, unlike `localtime`. It reads the time
    // zone from the environment (`TZ`), which this program never changes. A null result means
    // failure, and `tm` is not looked at then.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return None;
        }
        tm
    };
    let civil = Civil {
        year: i64::from(tm.tm_year) + 1900,
        month: u32::try_from(tm.tm_mon + 1).ok()?,
        day: u32::try_from(tm.tm_mday).ok()?,
        hour: u32::try_from(tm.tm_hour).ok()?,
        minute: u32::try_from(tm.tm_min).ok()?,
    };
    // `tm_gmtoff` is a `long`: 32 bits on some targets.
    #[allow(clippy::useless_conversion)]
    let offset = i64::from(tm.tm_gmtoff);
    Some((civil, offset))
}

/// What kind of entry a row is, in words.
pub fn kind_text(row: &Row) -> String {
    if row.link == Link::Broken {
        return t("table.type.broken_link").to_owned();
    }
    match row.kind {
        Kind::Dir => t("table.type.folder").to_owned(),
        Kind::Other => t("table.type.other").to_owned(),
        Kind::File => match kit_fs::extension(&row.label) {
            Some(ext) => tf("table.type.ext", &[("ext", &ext.to_uppercase())]),
            None => t("table.type.file").to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn sizes_use_powers_of_1024() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(1023), "1023 B");
        assert_eq!(size_text(1024), "1.0 KiB");
        assert_eq!(size_text(1536), "1.5 KiB");
        assert_eq!(size_text(10 * 1024), "10 KiB");
        assert_eq!(size_text(5 * 1024 * 1024), "5.0 MiB");
        assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3.0 GiB");
        assert_eq!(size_text(u64::MAX), "16384 PiB");
    }

    fn civil(year: i64, month: u32, day: u32, hour: u32, minute: u32) -> Civil {
        Civil {
            year,
            month,
            day,
            hour,
            minute,
        }
    }

    #[test]
    fn the_calendar_is_right_on_known_days() {
        assert_eq!(civil_from_unix(0), civil(1970, 1, 1, 0, 0));
        assert_eq!(civil_from_unix(1_796_560_200), civil(2026, 12, 6, 12, 30));
        // Leap days, the end of a century that is no leap year, and before 1970.
        assert_eq!(civil_from_unix(951_782_400), civil(2000, 2, 29, 0, 0));
        assert_eq!(civil_from_unix(4_107_542_340), civil(2100, 2, 28, 23, 59));
        assert_eq!(civil_from_unix(4_107_542_400), civil(2100, 3, 1, 0, 0));
        assert_eq!(civil_from_unix(-1), civil(1969, 12, 31, 23, 59));
        assert_eq!(civil_from_unix(-86_400 * 365), civil(1969, 1, 1, 0, 0));
    }

    #[test]
    fn a_format_fills_what_it_knows_and_leaves_the_rest() {
        let c = civil(2026, 3, 7, 9, 5);
        assert_eq!(format_civil(&c, "%Y-%m-%d %H:%M"), "2026-03-07 09:05");
        assert_eq!(format_civil(&c, "%d.%m.%Y %H:%M"), "07.03.2026 09:05");
        assert_eq!(format_civil(&c, "100%% %x %"), "100% %x %");
    }

    #[test]
    fn the_local_time_is_the_utc_time_moved_by_the_offset_of_the_system() {
        for seconds in [
            0_i64,
            1_796_560_200,
            1_700_000_000,
            1_720_000_000,
            951_782_400,
            -86_400,
        ] {
            let time = if seconds >= 0 {
                UNIX_EPOCH + Duration::from_secs(seconds as u64)
            } else {
                UNIX_EPOCH - Duration::from_secs(seconds.unsigned_abs())
            };
            let (local, offset) = local_time(time).expect("the system knows its time zone");
            // A zone is at most 14 hours from UTC, and the fields fit the offset.
            assert!(offset.abs() <= 14 * 3_600, "{offset}");
            assert_eq!(local, civil_from_unix(seconds + offset), "{seconds}");
        }
    }
}

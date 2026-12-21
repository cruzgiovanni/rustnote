use std::ffi::{c_char, c_int, c_long};

const DAY_MS: u128 = 24 * 60 * 60 * 1000;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[repr(C)]
struct Tm {
    tm_sec: c_int,
    tm_min: c_int,
    tm_hour: c_int,
    tm_mday: c_int,
    tm_mon: c_int,
    tm_year: c_int,
    tm_wday: c_int,
    tm_yday: c_int,
    tm_isdst: c_int,
    tm_gmtoff: c_long,
    tm_zone: *const c_char,
}

unsafe extern "C" {
    fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalDate {
    year: i32,
    month: usize,
    day: i32,
}

impl LocalDate {
    pub fn at(epoch_ms: u128) -> Self {
        let seconds = i64::try_from(epoch_ms / 1000).expect("file times fit in 64 bits");
        let mut tm = Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: std::ptr::null(),
        };
        let filled = unsafe { localtime_r(&seconds, &mut tm) };
        assert!(!filled.is_null(), "localtime_r failed for {seconds}");
        Self {
            year: tm.tm_year + 1900,
            month: usize::try_from(tm.tm_mon).expect("tm_mon is 0 to 11"),
            day: tm.tm_mday,
        }
    }
}

pub fn label(verb: &str, then_ms: u128, now_ms: u128) -> String {
    let then = LocalDate::at(then_ms);
    let today = LocalDate::at(now_ms);
    let yesterday = LocalDate::at(now_ms.saturating_sub(DAY_MS));
    format!("{verb} {}", describe(then, today, yesterday))
}

fn describe(then: LocalDate, today: LocalDate, yesterday: LocalDate) -> String {
    if then == today {
        return "Today".to_owned();
    }
    if then == yesterday {
        return "Yesterday".to_owned();
    }
    let month = MONTHS[then.month];
    if then.year == today.year {
        format!("{month} {}", then.day)
    } else {
        format!("{month} {}, {}", then.day, then.year)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: usize, day: i32) -> LocalDate {
        LocalDate { year, month, day }
    }

    #[test]
    fn recent_dates_are_relative_and_older_ones_are_spelled_out() {
        let today = date(2026, 11, 20);
        let yesterday = date(2026, 11, 19);
        assert_eq!(describe(today, today, yesterday), "Today");
        assert_eq!(describe(yesterday, today, yesterday), "Yesterday");
        assert_eq!(
            describe(date(2026, 11, 17), today, yesterday),
            "December 17"
        );
        assert_eq!(
            describe(date(2025, 0, 3), today, yesterday),
            "January 3, 2025"
        );
    }

    #[test]
    fn labels_use_the_local_calendar() {
        let now = 1_766_000_000_000;
        assert_eq!(label("Edited", now, now), "Edited Today");
        assert_eq!(label("Deleted", now - DAY_MS, now), "Deleted Yesterday");
        let date = LocalDate::at(now);
        assert!((1..=31).contains(&date.day));
        assert!(date.month < 12);
    }
}

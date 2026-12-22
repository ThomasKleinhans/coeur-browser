//! Local dates of the history. Windows owns the time zone rules.
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

/// Seconds between 1601, where Windows starts counting, and 1970.
const WINDOWS_EPOCH: u64 = 11_644_473_600;

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Moment {
    /// Days since 1 January 1970, in local time.
    day: i64,
    date: (u16, u16, u16),
    weekday: u16,
    hour: u16,
    minute: u16,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Days since 1 January 1970 in the Gregorian calendar.
fn day_number(year: u16, month: u16, day: u16) -> i64 {
    let (month, day) = (i64::from(month), i64::from(day));
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

impl Moment {
    /// None for a record made before times were kept.
    pub fn local(seconds: u64) -> Option<Self> {
        if seconds == 0 {
            return None;
        }
        let ticks = seconds
            .checked_add(WINDOWS_EPOCH)?
            .checked_mul(10_000_000)?;
        let file = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        // SAFETY: All pointers are to live, correctly typed values. A null zone
        // means the active one.
        let known = unsafe {
            FileTimeToSystemTime(&file, &mut utc) != 0
                && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
        };
        known.then(|| Self {
            day: day_number(local.wYear, local.wMonth, local.wDay),
            date: (local.wYear, local.wMonth, local.wDay),
            weekday: local.wDayOfWeek,
            hour: local.wHour,
            minute: local.wMinute,
        })
    }

    pub fn time(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// Heading of the day, seen from `today`.
    pub fn heading(&self, today: &Self) -> String {
        let weekday = DAYS[usize::from(self.weekday) % 7];
        let (year, month, day) = self.date;
        let month = MONTHS[usize::from(month.max(1) - 1) % 12];
        match today.day - self.day {
            0 => "Today".to_owned(),
            1 => "Yesterday".to_owned(),
            _ if year == today.date.0 => format!("{weekday} {day} {month}"),
            _ => format!("{day} {month} {year}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_days_across_leap_years() {
        for (date, expected) in [
            ((1970, 1, 1), 0),
            ((1970, 3, 1), 59),
            ((2000, 2, 29), 11_016),
            ((2000, 3, 1), 11_017),
            ((2026, 12, 22), 20_809),
        ] {
            assert_eq!(day_number(date.0, date.1, date.2), expected, "{date:?}");
        }
    }

    #[test]
    fn headings_name_recent_days_and_date_older_ones() {
        let day = |year, month, day, weekday| Moment {
            day: day_number(year, month, day),
            date: (year, month, day),
            weekday,
            hour: 9,
            minute: 5,
        };
        let today = day(2026, 3, 1, 0);
        assert_eq!(today.heading(&today), "Today");
        assert_eq!(day(2026, 2, 28, 6).heading(&today), "Yesterday");
        assert_eq!(day(2026, 2, 26, 4).heading(&today), "Thursday 26 February");
        assert_eq!(day(2025, 12, 31, 3).heading(&today), "31 December 2025");
        assert_eq!(today.time(), "09:05");
    }

    #[test]
    fn converts_the_current_time_and_rejects_missing_ones() {
        let moment = Moment::local(now()).unwrap();
        assert!(moment.day > 20_000 && moment.hour < 24 && moment.minute < 60);
        assert_eq!(Moment::local(0), None);
        assert_eq!(Moment::local(u64::MAX), None);
    }
}

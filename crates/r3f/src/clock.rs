use core::fmt;

use crate::sys::{self, svc};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct DateTime {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl DateTime {
    pub fn now() -> Self {
        Self::from_seconds(sys::milliseconds_since_1900() / 1000)
    }

    fn from_seconds(seconds: u64) -> Self {
        const DAYS_UNTIL_2000_MARCH: u32 = 36_584;
        const DAYS_PER_ERA: u32 = 146_097;

        let days = (seconds / 86_400) as u32;
        let time = (seconds % 86_400) as u32;
        let days = days + DAYS_PER_ERA - DAYS_UNTIL_2000_MARCH;
        let (era, day_of_era) = (days / DAYS_PER_ERA, days % DAYS_PER_ERA);
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (year_of_era * 365 + year_of_era / 4 - year_of_era / 100);
        let month = (day_of_year * 5 + 2) / 153;
        let day = day_of_year - (month * 153 + 2) / 5 + 1;
        let is_next_year = month >= 10;
        Self {
            year: 1600 + era * 400 + year_of_era + u32::from(is_next_year),
            month: if is_next_year { month - 9 } else { month + 3 },
            day,
            hour: time / 3600,
            minute: time / 60 % 60,
            second: time % 60,
        }
    }
}

impl fmt::Display for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { year, month, day, hour, minute, second } = self;
        write!(f, "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    started_at: u64,
}

impl Clock {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self { started_at: svc::system_tick() }
    }

    pub fn elapsed(&self) -> u32 {
        const TICKS_PER_SECOND: u64 = 268_111_856;
        ((svc::system_tick() - self.started_at) * 1000 / TICKS_PER_SECOND) as u32
    }

    pub fn restart(&mut self) -> u32 {
        let elapsed = self.elapsed();
        *self = Self::new();
        elapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_like_a_calendar() {
        let mut expected = (1900, 1, 1);
        for days in 0..90_000_u64 {
            let now = DateTime::from_seconds(days * 86_400 + 86_399);
            assert_eq!((now.year, now.month, now.day), expected, "{days}日後");
            assert_eq!((now.hour, now.minute, now.second), (23, 59, 59));
            let (year, month, day) = expected;
            let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let length = [31, 28 + u32::from(is_leap), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
            expected = if day < length[month as usize - 1] {
                (year, month, day + 1)
            } else if month < 12 {
                (year, month + 1, 1)
            } else {
                (year + 1, 1, 1)
            };
        }
    }

    #[test]
    fn times_are_written_with_fixed_widths() {
        let now = DateTime::from_seconds(1_798_146_309 + 2_208_988_800);
        assert_eq!(now.to_string(), "2026-12-24 21:05:09");
    }
}

//! Universal time arithmetic on the proleptic Gregorian calendar.

/// Seconds between 1900-01-01 and 1970-01-01, both at 00:00 GMT.
pub const UNIX_EPOCH_UNIVERSAL_TIME: i64 = 2_208_988_800;

const SECONDS_PER_DAY: i64 = 86_400;
/// Days from 0000-03-01 to 1900-01-01.
const EPOCH_DAYS: i64 = 693_901;
const DAYS_PER_ERA: i64 = 146_097;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodedTime {
    pub second: i64,
    pub minute: i64,
    pub hour: i64,
    pub date: i64,
    pub month: i64,
    pub year: i64,
    /// Monday is zero.
    pub day_of_week: i64,
}

pub const fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    if month == 2 {
        if leap { 29 } else { 28 }
    } else if matches!(month, 4 | 6 | 9 | 11) {
        30
    } else {
        31
    }
}

/// Days from 1900-01-01 to the given date.
const fn days_from_date(year: i64, month: i64, date: i64) -> i64 {
    // Counting years from March puts the leap day at the end of the year.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_from_march = (month + 9) % 12;
    let day_of_year = (153 * month_from_march + 2) / 5 + date - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * DAYS_PER_ERA + day_of_era - EPOCH_DAYS
}

const fn date_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + EPOCH_DAYS;
    let era = days.div_euclid(DAYS_PER_ERA);
    let day_of_era = days.rem_euclid(DAYS_PER_ERA);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let date = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = (month_from_march + 2) % 12 + 1;
    let march_year = era * 400 + year_of_era;
    let year = if month <= 2 {
        march_year + 1
    } else {
        march_year
    };
    (year, month, date)
}

/// Decode `universal_time` in the zone `zone_seconds` west of GMT.
pub const fn decode(universal_time: i64, zone_seconds: i64) -> DecodedTime {
    let local = universal_time - zone_seconds;
    let days = local.div_euclid(SECONDS_PER_DAY);
    let seconds = local.rem_euclid(SECONDS_PER_DAY);
    let (year, month, date) = date_from_days(days);
    DecodedTime {
        second: seconds % 60,
        minute: seconds / 60 % 60,
        hour: seconds / 3600,
        date,
        month,
        year,
        // 1900-01-01 was a Monday.
        day_of_week: days.rem_euclid(7),
    }
}

/// Encode a calendar time, or `None` when it does not fit in an `i64`.
pub fn encode(
    second: i64,
    minute: i64,
    hour: i64,
    date: i64,
    month: i64,
    year: i64,
    zone_seconds: i64,
) -> Option<i64> {
    // Bounding the year keeps the day arithmetic below from overflowing.
    if year > i64::MAX / DAYS_PER_ERA {
        return None;
    }
    days_from_date(year, month, date)
        .checked_mul(SECONDS_PER_DAY)?
        .checked_add(hour * 3600 + minute * 60 + second + zone_seconds)
}

/// Resolve a two-digit year to the year within fifty years of `current_year`.
pub const fn full_year(year: i64, current_year: i64) -> i64 {
    if year >= 100 {
        return year;
    }
    let first = current_year - 50;
    first + (year - first).rem_euclid(100)
}

//! A UTC instant in whole seconds, RFC 3339 on the wire.
//!
//! Report timestamps need only formatting and parsing of one fixed shape, so
//! they are not worth a date-time dependency on every profiled build.

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

const SECONDS_PER_DAY: i64 = 86_400;
/// `0000-01-01T00:00:00Z`: RFC 3339 has four-digit years only.
const MIN_SECONDS: i64 = -62_167_219_200;
/// `9999-12-31T23:59:59Z`.
const MAX_SECONDS: i64 = 253_402_300_799;

/// Whole seconds since the Unix epoch, within the years RFC 3339 can write
/// (0000 to 9999). Serialized as `2026-08-27T10:15:42Z`; parsing also accepts
/// fractional seconds (truncated) and numeric offsets (converted to UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcTimestamp(i64);

impl UtcTimestamp {
    /// `None` outside years 0000 to 9999.
    pub fn from_unix_seconds(seconds: i64) -> Option<Self> {
        (MIN_SECONDS..=MAX_SECONDS)
            .contains(&seconds)
            .then_some(Self(seconds))
    }

    pub fn unix_seconds(self) -> i64 {
        self.0
    }

    /// The current time, truncated to whole seconds. A system clock outside
    /// the representable years is clamped to the nearest one.
    pub fn now() -> Self {
        let seconds = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(after) => i64::try_from(after.as_secs()).unwrap_or(MAX_SECONDS),
            Err(before) => i64::try_from(before.duration().as_secs()).map_or(MIN_SECONDS, |s| -s),
        };
        Self(seconds.clamp(MIN_SECONDS, MAX_SECONDS))
    }
}

impl fmt::Display for UtcTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let days = self.0.div_euclid(SECONDS_PER_DAY);
        let second_of_day = self.0.rem_euclid(SECONDS_PER_DAY);
        let (year, month, day) = civil_from_days(days);
        write!(
            f,
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
            second_of_day / 3600,
            second_of_day / 60 % 60,
            second_of_day % 60
        )
    }
}

/// Why a string is not an RFC 3339 timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseTimestampError(&'static str);

impl fmt::Display for ParseTimestampError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid RFC 3339 timestamp: {}", self.0)
    }
}

impl std::error::Error for ParseTimestampError {}

impl FromStr for UtcTimestamp {
    type Err = ParseTimestampError;

    /// `YYYY-MM-DDTHH:MM:SS[.fraction](Z|+HH:MM|-HH:MM)`; `t` and `z` may be
    /// lowercase.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let b = s.as_bytes();
        if b.len() < 20 {
            return Err(ParseTimestampError("too short"));
        }
        let separators = [(4, b'-'), (7, b'-'), (13, b':'), (16, b':')];
        if separators.iter().any(|&(i, c)| b[i] != c) || !matches!(b[10], b'T' | b't') {
            return Err(ParseTimestampError("expected YYYY-MM-DDTHH:MM:SS"));
        }
        let year = digits(&b[0..4])?;
        let month = digits(&b[5..7])?;
        let day = digits(&b[8..10])?;
        let hour = digits(&b[11..13])?;
        let minute = digits(&b[14..16])?;
        let second = digits(&b[17..19])?;
        if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
            return Err(ParseTimestampError("date out of range"));
        }
        if hour > 23 || minute > 59 || second > 59 {
            return Err(ParseTimestampError("time out of range"));
        }

        let mut rest = &b[19..];
        if let Some(fraction) = rest.strip_prefix(b".") {
            let len = fraction.iter().take_while(|c| c.is_ascii_digit()).count();
            if len == 0 {
                return Err(ParseTimestampError("empty fractional seconds"));
            }
            rest = &fraction[len..];
        }
        let offset_seconds = match rest {
            [b'Z' | b'z'] => 0,
            [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2] => {
                let hours = digits(&[*h1, *h2])?;
                let minutes = digits(&[*m1, *m2])?;
                if hours > 23 || minutes > 59 {
                    return Err(ParseTimestampError("offset out of range"));
                }
                let offset = hours * 3600 + minutes * 60;
                if *sign == b'-' {
                    -offset
                } else {
                    offset
                }
            }
            _ => return Err(ParseTimestampError("expected Z or a +HH:MM offset")),
        };

        let local = days_from_civil(year, month, day) * SECONDS_PER_DAY
            + hour * 3600
            + minute * 60
            + second;
        Self::from_unix_seconds(local - offset_seconds)
            .ok_or(ParseTimestampError("outside years 0000 to 9999 in UTC"))
    }
}

impl Serialize for UtcTimestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for UtcTimestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TimestampVisitor;

        impl Visitor<'_> for TimestampVisitor {
            type Value = UtcTimestamp;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an RFC 3339 timestamp")
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<UtcTimestamp, E> {
                value.parse().map_err(E::custom)
            }
        }

        deserializer.deserialize_str(TimestampVisitor)
    }
}

fn digits(b: &[u8]) -> Result<i64, ParseTimestampError> {
    b.iter().try_fold(0, |acc, c| {
        if c.is_ascii_digit() {
            Ok(acc * 10 + i64::from(c - b'0'))
        } else {
            Err(ParseTimestampError("expected a digit"))
        }
    })
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

// Days since 1970-01-01 of a proleptic Gregorian date, and back: Howard
// Hinnant's `days_from_civil` / `civil_from_days`
// (https://howardhinnant.github.io/date_algorithms.html).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use crate::json::UtcTimestamp;

    fn ts(s: &str) -> UtcTimestamp {
        s.parse().unwrap()
    }

    #[test]
    fn round_trips_through_the_wire_format() {
        // Epoch, a leap day, century non-leap and leap boundaries, both ends
        // of the representable range.
        for (wire, seconds) in [
            ("1970-01-01T00:00:00Z", 0),
            ("2024-02-29T23:59:59Z", 1_709_251_199),
            ("1900-03-01T00:00:00Z", -2_203_891_200),
            ("2000-02-29T12:00:00Z", 951_825_600),
            ("1969-12-31T23:59:59Z", -1),
            ("0000-01-01T00:00:00Z", -62_167_219_200),
            ("9999-12-31T23:59:59Z", 253_402_300_799),
        ] {
            let parsed = ts(wire);
            assert_eq!(parsed.unix_seconds(), seconds, "{wire}");
            assert_eq!(parsed.to_string(), wire);
            assert_eq!(
                serde_json::to_string(&parsed).unwrap(),
                format!("\"{wire}\"")
            );
            assert_eq!(
                serde_json::from_str::<UtcTimestamp>(&format!("\"{wire}\"")).unwrap(),
                parsed
            );
        }
    }

    #[test]
    fn every_day_of_a_leap_cycle_round_trips() {
        let start = ts("1999-12-31T00:00:00Z").unix_seconds();
        for day in 0..(4 * 366) {
            let t = UtcTimestamp::from_unix_seconds(start + day * 86_400 + 3_723).unwrap();
            assert_eq!(ts(&t.to_string()), t);
        }
    }

    #[test]
    fn accepts_fractions_offsets_and_lowercase() {
        let expected = ts("2026-11-15T14:30:00Z");
        for wire in [
            "2026-11-15T14:30:00.999999Z",
            "2026-11-15t14:30:00z",
            "2026-11-15T15:30:00+01:00",
            "2026-11-15T09:00:00-05:30",
            "2026-11-16T00:00:00.5+09:30",
        ] {
            assert_eq!(ts(wire), expected, "{wire}");
        }
    }

    #[test]
    fn rejects_malformed_and_out_of_range_input() {
        for wire in [
            "",
            "2026-11-15",
            "2026-11-15 14:30:00Z",
            "2026-11-15T14:30:00",
            "2026-11-15T14:30:00.Z",
            "2026-11-15T14:30:00+0100",
            "2026-11-15T14:30:00+24:00",
            "2026-13-01T00:00:00Z",
            "2026-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "2026-04-31T00:00:00Z",
            "2026-11-15T24:00:00Z",
            "2026-11-15T14:60:00Z",
            "2026-11-15T14:30:60Z",
            "20x6-11-15T14:30:00Z",
            "0000-01-01T00:00:00+00:01",
            "9999-12-31T23:59:59-00:01",
        ] {
            assert!(wire.parse::<UtcTimestamp>().is_err(), "{wire}");
        }
        assert!(serde_json::from_str::<UtcTimestamp>("1700000000").is_err());
        assert_eq!(UtcTimestamp::from_unix_seconds(253_402_300_800), None);
        assert_eq!(UtcTimestamp::from_unix_seconds(-62_167_219_201), None);
    }
}

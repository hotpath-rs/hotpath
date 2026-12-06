//! Serde for report timestamps as RFC 3339, the drop-in for
//! `time::serde::rfc3339`. That module needs `time`'s `serde` and
//! `formatting` features, which imply `std` and `serde_core/alloc`; enabling
//! them from hotpath would switch them on in the profiled program's own
//! `time` as well. Parsing stays with `time` (`parsing` alone); formatting is
//! written here and produces the same bytes as `time`'s `Rfc3339` formatter,
//! including its errors.

use serde::{de, ser, Deserialize, Deserializer, Serialize, Serializer};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

pub(crate) fn serialize<S: Serializer>(
    datetime: &OffsetDateTime,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    format(datetime)
        .map_err(ser::Error::custom)?
        .serialize(serializer)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<OffsetDateTime, D::Error> {
    OffsetDateTime::parse(&String::deserialize(deserializer)?, &Rfc3339).map_err(de::Error::custom)
}

pub(crate) mod option {
    use serde::{de, ser, Deserialize, Deserializer, Serialize, Serializer};
    use time::format_description::well_known::Rfc3339;
    use time::OffsetDateTime;

    pub(crate) fn serialize<S: Serializer>(
        datetime: &Option<OffsetDateTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        datetime
            .as_ref()
            .map(crate::json::rfc3339::format)
            .transpose()
            .map_err(ser::Error::custom)?
            .serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<OffsetDateTime>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|s| OffsetDateTime::parse(&s, &Rfc3339))
            .transpose()
            .map_err(de::Error::custom)
    }
}

/// `time`'s `Rfc3339` formatter: four-digit year, trailing zeros of the
/// fraction dropped (none when whole), `Z` for UTC, else `+HH:MM`.
fn format(datetime: &OffsetDateTime) -> Result<String, &'static str> {
    let offset = datetime.offset();
    if !(0..10_000).contains(&datetime.year()) {
        return Err("RFC 3339 needs a year from 0000 to 9999");
    }
    if offset.seconds_past_minute() != 0 {
        return Err("RFC 3339 cannot express an offset with seconds");
    }
    let mut out = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        datetime.year(),
        u8::from(datetime.month()),
        datetime.day(),
        datetime.hour(),
        datetime.minute(),
        datetime.second()
    );
    if datetime.nanosecond() != 0 {
        out.push_str(format!(".{:09}", datetime.nanosecond()).trim_end_matches('0'));
    }
    if offset.is_utc() {
        out.push('Z');
    } else {
        out.push_str(&format!(
            "{}{:02}:{:02}",
            if offset.is_negative() { '-' } else { '+' },
            offset.whole_hours().unsigned_abs(),
            offset.minutes_past_hour().unsigned_abs()
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use time::format_description::well_known::Rfc3339;
    use time::macros::{datetime, offset};
    use time::OffsetDateTime;

    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Stamp {
        #[serde(with = "crate::json::rfc3339")]
        at: OffsetDateTime,
        #[serde(default, with = "crate::json::rfc3339::option")]
        maybe: Option<OffsetDateTime>,
    }

    /// Byte-identical to `time`'s formatter, errors included.
    #[test]
    fn formats_like_time() {
        for at in [
            datetime!(2026-08-27 10:15:42 UTC),
            datetime!(9999-12-31 23:59:59.999_999_999 UTC),
            datetime!(2024-02-29 12:00:00.120 UTC),
            datetime!(2026-11-15 09:00:00 -00:30),
            datetime!(-0001-12-31 00:00:00 UTC),
            datetime!(2026-11-15 09:00:00 UTC).to_offset(offset!(+01:00:30)),
        ] {
            assert_eq!(
                crate::json::rfc3339::format(&at).ok(),
                at.format(&Rfc3339).ok(),
                "{at}"
            );
        }
    }

    #[test]
    fn round_trips_and_rejects_invalid() {
        let stamp = Stamp {
            at: datetime!(2026-08-27 10:15:42 UTC),
            maybe: Some(datetime!(2026-11-15 15:30:00.25 +01:00)),
        };
        let wire = serde_json::to_string(&stamp).unwrap();
        assert_eq!(
            wire,
            r#"{"at":"2026-08-27T10:15:42Z","maybe":"2026-11-15T15:30:00.25+01:00"}"#
        );
        assert_eq!(serde_json::from_str::<Stamp>(&wire).unwrap(), stamp);
        for wire in [
            r#"{"at":"2026-08-27T10:15:42Z"}"#,
            r#"{"at":"2026-08-27T10:15:42Z","maybe":null}"#,
        ] {
            assert_eq!(serde_json::from_str::<Stamp>(wire).unwrap().maybe, None);
        }
        for wire in [
            r#"{"at":"2026-02-30T00:00:00Z"}"#,
            r#"{"at":1700000000}"#,
            r#"{"at":"2026-08-27T10:15:42Z","maybe":"yesterday"}"#,
        ] {
            assert!(serde_json::from_str::<Stamp>(wire).is_err(), "{wire}");
        }
    }
}

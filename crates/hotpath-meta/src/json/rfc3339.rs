//! Serde for report timestamps as RFC 3339, the drop-in for
//! `time::serde::rfc3339`. That module needs `time`'s `serde` and
//! `formatting` features, which imply `std` and `serde_core/alloc`; enabling
//! them from hotpath would switch them on in the profiled program's own
//! `time` as well. Parsing stays with `time` (`parsing` alone); formatting is
//! written here and produces the same bytes as `time`'s `Rfc3339` formatter,
//! including its errors.

use serde::de::{self, Visitor};
use serde::{ser, Deserializer, Serializer};
use std::fmt;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

pub(crate) fn serialize<S: Serializer>(
    datetime: &OffsetDateTime,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&format(datetime).map_err(ser::Error::custom)?)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<OffsetDateTime, D::Error> {
    deserializer.deserialize_str(Rfc3339Visitor)
}

pub(crate) mod option {
    use serde::de::{self, Visitor};
    use serde::{Deserializer, Serializer};
    use std::fmt;
    use time::OffsetDateTime;

    pub(crate) fn serialize<S: Serializer>(
        datetime: &Option<OffsetDateTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match datetime {
            Some(datetime) => crate::json::rfc3339::serialize(datetime, serializer),
            None => serializer.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<OffsetDateTime>, D::Error> {
        struct OptionVisitor;

        impl<'de> Visitor<'de> for OptionVisitor {
            type Value = Option<OffsetDateTime>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an RFC 3339 timestamp or null")
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(None)
            }

            fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Self::Value, D::Error> {
                crate::json::rfc3339::deserialize(d).map(Some)
            }
        }

        deserializer.deserialize_option(OptionVisitor)
    }
}

struct Rfc3339Visitor;

impl Visitor<'_> for Rfc3339Visitor {
    type Value = OffsetDateTime;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an RFC 3339 timestamp")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<OffsetDateTime, E> {
        OffsetDateTime::parse(value, &Rfc3339).map_err(E::custom)
    }
}

/// `time`'s `Rfc3339` formatter: four-digit year, trailing zeros of the
/// fraction dropped (none when whole), `Z` for UTC, else `+HH:MM`.
fn format(datetime: &OffsetDateTime) -> Result<String, &'static str> {
    if !(0..10_000).contains(&datetime.year()) {
        return Err("RFC 3339 needs a year from 0000 to 9999");
    }
    let offset = datetime.offset();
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
    let nanos = datetime.nanosecond();
    if nanos != 0 {
        let fraction = format!(".{nanos:09}");
        out.push_str(fraction.trim_end_matches('0'));
    }
    if offset.is_utc() {
        out.push('Z');
    } else {
        let sign = if offset.is_negative() { '-' } else { '+' };
        out.push_str(&format!(
            "{sign}{:02}:{:02}",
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

    /// Byte-identical to `time::serde::rfc3339`, errors included.
    #[test]
    fn formats_like_time() {
        let cases = [
            datetime!(2026-08-27 10:15:42 UTC),
            datetime!(1970-01-01 00:00:00 UTC),
            datetime!(0000-01-01 00:00:00 UTC),
            datetime!(9999-12-31 23:59:59.999_999_999 UTC),
            datetime!(2024-02-29 12:00:00.5 UTC),
            datetime!(2024-02-29 12:00:00.000_000_1 UTC),
            datetime!(2024-02-29 12:00:00.120_000_000 UTC),
            datetime!(2026-11-15 15:30:00 +01:00),
            datetime!(2026-11-15 09:00:00 -05:30),
            datetime!(2026-11-15 09:00:00 -00:30),
            datetime!(2026-11-15 09:00:00 +23:59),
            datetime!(-0001-12-31 00:00:00 UTC),
            datetime!(2026-11-15 09:00:00 UTC).to_offset(offset!(+01:00:30)),
        ];
        for at in cases {
            assert_eq!(
                crate::json::rfc3339::format(&at).ok(),
                at.format(&Rfc3339).ok(),
                "{at}"
            );
        }
    }

    #[test]
    fn round_trips_through_serde() {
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

        let absent: Stamp = serde_json::from_str(r#"{"at":"2026-08-27T10:15:42Z"}"#).unwrap();
        assert_eq!(absent.maybe, None);
        let null: Stamp =
            serde_json::from_str(r#"{"at":"2026-08-27T10:15:42Z","maybe":null}"#).unwrap();
        assert_eq!(null.maybe, None);
    }

    #[test]
    fn rejects_what_time_rejects() {
        for wire in [
            r#"{"at":"2026-08-27"}"#,
            r#"{"at":"2026-02-30T00:00:00Z"}"#,
            r#"{"at":1700000000}"#,
            r#"{"at":"2026-08-27T10:15:42Z","maybe":"yesterday"}"#,
        ] {
            assert!(serde_json::from_str::<Stamp>(wire).is_err(), "{wire}");
        }
        let far = Stamp {
            at: datetime!(-0001-12-31 00:00:00 UTC),
            maybe: None,
        };
        assert!(serde_json::to_string(&far).is_err());
    }
}

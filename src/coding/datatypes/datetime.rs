// src/coding/datatypes/datetime.rs
//
// Dates and times
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Date-Time (EXI §7.1.8).

use super::*;

/// Which fields a kind has: year, month, day, time (the components
/// table in the module documentation).
fn fields(kind: DateTimeKind) -> (bool, bool, bool, bool) {
    use DateTimeKind::*;
    match kind {
        GYear => (true, false, false, false),
        GYearMonth => (true, true, false, false),
        Date => (true, true, true, false),
        DateTime => (true, true, true, true),
        GMonth => (false, true, false, false),
        GMonthDay => (false, true, true, false),
        GDay => (false, false, true, false),
        Time => (false, false, false, true),
    }
}

/// # Errors
///
/// `ErrorKind::Value` when a field is out of the range [`DateTime`]
/// documents.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_datetime};
/// use exi::{DateTime, DateTimeKind};
/// let base = DateTime { kind: DateTimeKind::Date, year: 2026, month: 11, day: 21, hour: 0,
///                       minute: 0, second: 0, fraction: None, tz_minutes: None };
/// let enc = |d| { let mut e = ByteEncoder::new(Vec::new()); write_datetime(&mut e, S, &d).map(|_| e.into_sink()) };
/// assert_eq!(enc(base)?, [0x00, 0x1A, 0x75, 0x01, 0x00]);           // 26, 11×32+21, no zone
/// let dt = DateTime { kind: DateTimeKind::DateTime, hour: 22, minute: 35, tz_minutes: Some(0), ..base };
/// assert_eq!(enc(dt)?, [0x00, 0x1A, 0x75, 0x01, 0xC0, 0x68, 0x01, 0x00, 0x01, 0x80, 0x03]);
/// let y = DateTime { kind: DateTimeKind::GYear, year: 1999, ..base };
/// assert_eq!(enc(y)?, [0x01, 0x00, 0x00]);                          // year −1 from 2000
/// let bad = DateTime { month: 13, ..base };
/// assert_eq!(enc(bad).unwrap_err().kind(), exi::ErrorKind::Value);
/// let far = DateTime { tz_minutes: Some(841), ..base };              // beyond +14:00
/// assert_eq!(enc(far).unwrap_err().kind(), exi::ErrorKind::Value);
/// let long = DateTime { kind: DateTimeKind::Time, fraction: Some((u64::MAX, 19)), ..base };
/// assert_eq!(enc(long).unwrap_err().kind(), exi::ErrorKind::Value);   // 20 digits
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_datetime<E: Encoder>(
    e: &mut E,
    ch: Channel,
    d: &DateTime,
) -> Result<()> {
    use DateTimeKind::*;
    let bad = || err(ErrorKind::Value, "date-time field out of range");
    let (has_year, has_month, has_day, has_time) = fields(d.kind);
    if (has_month && !(1..=12).contains(&d.month))
        || (has_day && !(1..=31).contains(&d.day))
    {
        return Err(bad());
    }
    if has_time {
        if d.hour > 24 || d.minute > 59 || d.second > 59 {
            return Err(bad());
        }
        if d.hour == 24
            && (d.minute != 0
                || d.second != 0
                || d.fraction.is_some_and(|(v, _)| v != 0))
        {
            return Err(bad());
        }
        if let Some((v, digits)) = d.fraction {
            if digits == 0 || !fraction_fits(v, digits) {
                return Err(bad());
            }
        }
    }
    if d.tz_minutes.is_some_and(|tz| !(-840..=840).contains(&tz)) {
        return Err(bad());
    }
    if has_year {
        write_int(e, ch, d.year.checked_sub(2000).ok_or_else(bad)?)?;
    }
    if has_month || has_day {
        let month = if has_month { d.month as u32 } else { 0 };
        // gYearMonth and gMonth have no day, but their MonthDay
        // component has room for one: values read from text carry 0;
        // Canonical EXI under utcTime carries the day its conversion
        // gives, as EXIficient writes it.
        let day = if has_day
            || (matches!(d.kind, GYearMonth | GMonth) && d.day <= 31)
        {
            d.day as u32
        } else {
            0
        };
        e.nbit(ch, month * 32 + day, 9)?;
    }
    if has_time {
        e.nbit(
            ch,
            ((d.hour as u32 * 64) + d.minute as u32) * 64 + d.second as u32,
            17,
        )?;
        match d.fraction {
            Some((v, digits)) => {
                write_bool(e, ch, true)?;
                write_uint(e, ch, reverse_digits(v, digits))?;
            }
            None => write_bool(e, ch, false)?,
        }
    }
    match d.tz_minutes {
        Some(tz) => {
            write_bool(e, ch, true)?;
            let (h, m) = (tz as i32 / 60, tz as i32 % 60);
            e.nbit(ch, (h * 64 + m + 896) as u32, 11)
        }
        None => write_bool(e, ch, false),
    }
}

/// # Errors
///
/// `ErrorKind::Value` for a component out of range (month above 12,
/// minutes above 59, a time zone beyond ±14:00).
///
/// Round trips, including a negative time zone, hour 24, and a fraction
/// whose trailing zero is lost on the wire (.050 reads back as .05):
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::{ByteEncoder, ByteDecoder}, datatypes::*};
/// use exi::{DateTime, DateTimeKind::*};
/// let z = DateTime { kind: DateTime, year: 1, month: 2, day: 29, hour: 24, minute: 0, second: 0,
///                    fraction: None, tz_minutes: Some(-330) };
/// let t = DateTime { kind: Time, year: 0, month: 0, day: 0, hour: 23, minute: 59, second: 59,
///                    fraction: Some((5, 3)), tz_minutes: Some(840) };
/// let g = DateTime { kind: GDay, year: 0, month: 0, day: 31, hour: 0, minute: 0, second: 0,
///                    fraction: None, tz_minutes: None };
/// for v in [z, t, g] {
///     let mut e = ByteEncoder::new(Vec::new());
///     write_datetime(&mut e, S, &v)?;
///     let bytes = e.into_sink();
///     assert_eq!(read_datetime(&mut ByteDecoder::new(&bytes, &[]), S, v.kind, 64)?, v);
/// }
/// let lossy = DateTime { fraction: Some((50, 3)), ..t };
/// let mut e = ByteEncoder::new(Vec::new());
/// write_datetime(&mut e, S, &lossy)?;
/// let bytes = e.into_sink();
/// assert_eq!(read_datetime(&mut ByteDecoder::new(&bytes, &[]), S, Time, 64)?.fraction, Some((5, 2)));
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_datetime<D: Decoder>(
    d: &mut D,
    ch: Channel,
    kind: DateTimeKind,
    max_octets: u32,
) -> Result<DateTime> {
    let bad = || err(ErrorKind::Value, "date-time component out of range");
    let (has_year, has_month, has_day, has_time) = fields(kind);
    let has_monthday = has_month || has_day;
    let mut out = crate::value::DateTime {
        kind,
        year: 0,
        month: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
        fraction: None,
        tz_minutes: None,
    };
    if has_year {
        out.year =
            read_int(d, ch, max_octets)?.checked_add(2000).ok_or_else(bad)?;
    }
    if has_monthday {
        let md = d.nbit(ch, 9)?;
        out.month = (md / 32) as u8;
        out.day = (md % 32) as u8;
        if out.month > 12 {
            return Err(bad());
        }
    }
    if has_time {
        let t = d.nbit(ch, 17)?;
        out.second = (t % 64) as u8;
        out.minute = ((t / 64) % 64) as u8;
        out.hour = (t / 4096) as u8;
        if out.hour > 24 || out.minute > 59 || out.second > 59 {
            return Err(bad());
        }
        if read_bool(d, ch)? {
            let rev = read_uint(d, ch, max_octets)?;
            out.fraction = Some(match unreverse(rev).ok_or_else(bad)? {
                (_, 0) => (0, 1),
                other => other,
            });
        }
    }
    if read_bool(d, ch)? {
        let t = d.nbit(ch, 11)? as i32 - 896;
        let (h, m) = (t / 64, t % 64);
        if m.abs() > 59 || (h * 60 + m).abs() > 840 {
            return Err(bad());
        }
        out.tz_minutes = Some((h * 60 + m) as i16);
    }
    Ok(out)
}

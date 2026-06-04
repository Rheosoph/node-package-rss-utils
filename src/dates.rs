use crate::types::FeedItem;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

/// Normalized date field selection for item date filtering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DateField {
    ReleaseDate,
    Published,
    Updated,
    Any,
}

impl DateField {
    pub(crate) fn parse(input: &str) -> Result<Self, String> {
        match input.trim() {
            "" | "release_date" => Ok(Self::ReleaseDate),
            "published" => Ok(Self::Published),
            "updated" => Ok(Self::Updated),
            "any" => Ok(Self::Any),
            other => Err(format!(
                "Unsupported date_field '{other}'. Use release_date, published, updated, or any."
            )),
        }
    }
}

/// Inclusive UTC date-time range produced from a user date bound.
///
/// Date-only inputs are expanded to the full requested precision. For example,
/// `2026-06-04` covers `2026-06-04T00:00:00Z` through
/// `2026-06-04T23:59:59Z`.
#[derive(Clone, Debug)]
pub(crate) struct DateRange {
    pub(crate) start: DateTime<Utc>,
    pub(crate) end: DateTime<Utc>,
}

pub(crate) fn format_datetime(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub(crate) fn item_release_timestamp(item: &FeedItem, date_field: DateField) -> Option<i64> {
    match date_field {
        DateField::ReleaseDate => item
            .release_timestamp
            .or_else(|| parse_item_date(item.release_date.as_deref()))
            .or_else(|| parse_item_date(item.published.as_deref()))
            .or_else(|| parse_item_date(item.updated.as_deref())),
        DateField::Published => parse_item_date(item.published.as_deref()),
        DateField::Updated => parse_item_date(item.updated.as_deref()),
        DateField::Any => item
            .release_timestamp
            .or_else(|| parse_item_date(item.release_date.as_deref()))
            .or_else(|| parse_item_date(item.published.as_deref()))
            .or_else(|| parse_item_date(item.updated.as_deref())),
    }
}

pub(crate) fn parse_item_date(input: Option<&str>) -> Option<i64> {
    input
        .and_then(|date| parse_date_range(date).ok())
        .map(|range| range.start.timestamp())
}

pub(crate) fn parse_optional_date_range(input: &str) -> Result<Option<DateRange>, String> {
    if input.trim().is_empty() {
        Ok(None)
    } else {
        parse_date_range(input).map(Some)
    }
}

/// Convert a Flow-Like date pin value into the text consumed by the RSS date parser.
///
/// The runtime commonly sends date pins as strings, but some producers wrap cell
/// values as `{ "Date": { "iso": "..." } }`. Keeping this conversion at the
/// date boundary lets nodes use `VariableType::Date` without losing support for
/// direct feed date strings in tests and programmatic callers.
pub(crate) fn input_date_value_to_string(input: Option<&Value>) -> String {
    let Some(value) = input else {
        return String::new();
    };

    match value {
        Value::Null | Value::Bool(_) | Value::Array(_) => String::new(),
        Value::Number(number) => number.to_string(),
        Value::String(value) => value.trim().to_string(),
        Value::Object(object) => {
            if let Some(date_value) = object.get("Date") {
                return date_object_to_string(date_value);
            }

            ["iso", "date", "value", "text"]
                .into_iter()
                .find_map(|key| object.get(key).and_then(Value::as_str))
                .unwrap_or_default()
                .trim()
                .to_string()
        }
    }
}

fn date_object_to_string(value: &Value) -> String {
    match value {
        Value::String(value) => value.trim().to_string(),
        Value::Object(object) => ["iso", "date", "value", "text"]
            .into_iter()
            .find_map(|key| object.get(key).and_then(Value::as_str))
            .unwrap_or_default()
            .trim()
            .to_string(),
        _ => String::new(),
    }
}

pub(crate) fn parse_date_range(input: &str) -> Result<DateRange, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Date value is empty".to_string());
    }

    if let Some(range) = parse_date_precision_range(input) {
        return Ok(range);
    }

    if let Some(date) = parse_unix_timestamp(input) {
        return Ok(DateRange {
            start: date,
            end: date,
        });
    }

    if let Some(date) = parse_exact_datetime(input) {
        return Ok(DateRange {
            start: date,
            end: date,
        });
    }

    Err(format!("Could not parse release date '{input}'"))
}

fn parse_exact_datetime(input: &str) -> Option<DateTime<Utc>> {
    let normalized = rewrite_timezone_abbreviations(input);

    DateTime::parse_from_rfc3339(input)
        .or_else(|_| DateTime::parse_from_rfc3339(&normalized))
        .or_else(|_| DateTime::parse_from_rfc2822(input))
        .or_else(|_| DateTime::parse_from_rfc2822(&normalized))
        .map(|date| date.with_timezone(&Utc))
        .ok()
        .or_else(|| parse_http_date_to_utc(input))
        .or_else(|| parse_http_date_to_utc(&normalized))
        .or_else(|| parse_offset_datetime(&normalized))
        .or_else(|| parse_naive_datetime_as_utc(&normalized))
}

fn parse_http_date_to_utc(input: &str) -> Option<DateTime<Utc>> {
    httpdate::parse_http_date(input)
        .ok()
        .and_then(system_time_to_utc)
}

fn system_time_to_utc(time: SystemTime) -> Option<DateTime<Utc>> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            DateTime::<Utc>::from_timestamp(duration.as_secs() as i64, duration.subsec_nanos())
        }
        Err(error) => {
            let duration = error.duration();
            let seconds = duration.as_secs() as i64;
            let nanos = duration.subsec_nanos();
            if nanos == 0 {
                DateTime::<Utc>::from_timestamp(-seconds, 0)
            } else {
                DateTime::<Utc>::from_timestamp(-seconds - 1, 1_000_000_000 - nanos)
            }
        }
    }
}

fn parse_offset_datetime(input: &str) -> Option<DateTime<Utc>> {
    const FORMATS: &[&str] = &[
        "%Y-%m-%d %H:%M:%S%.f %:z",
        "%Y-%m-%d %H:%M:%S%.f %z",
        "%Y/%m/%d %H:%M:%S%.f %:z",
        "%Y/%m/%d %H:%M:%S%.f %z",
        "%a, %d %b %Y %H:%M:%S %z",
        "%a, %e %b %Y %H:%M:%S %z",
        "%d %b %Y %H:%M:%S %z",
        "%e %b %Y %H:%M:%S %z",
        "%a %b %e %H:%M:%S %z %Y",
        "%a %b %d %H:%M:%S %z %Y",
    ];

    FORMATS.iter().find_map(|format| {
        DateTime::parse_from_str(input, format)
            .map(|date| date.with_timezone(&Utc))
            .ok()
    })
}

fn parse_naive_datetime_as_utc(input: &str) -> Option<DateTime<Utc>> {
    const FORMATS: &[&str] = &[
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S%.f",
        "%Y/%m/%d %H:%M",
        "%d %b %Y %H:%M:%S",
        "%e %b %Y %H:%M:%S",
        "%B %e, %Y %H:%M:%S",
        "%b %e, %Y %H:%M:%S",
    ];

    FORMATS.iter().find_map(|format| {
        NaiveDateTime::parse_from_str(input, format)
            .ok()
            .map(|date| Utc.from_utc_datetime(&date))
    })
}

fn parse_date_precision_range(input: &str) -> Option<DateRange> {
    let normalized = input.trim().replace('/', "-");
    let parts: Vec<&str> = normalized.split('-').collect();

    if parts.len() == 1 && parts[0].len() == 4 && parts[0].chars().all(|c| c.is_ascii_digit()) {
        let year = parts[0].parse::<i32>().ok()?;
        return range_for_date_parts(year, 1, 1, DatePrecision::Year);
    }

    if parts.len() == 2
        && parts[0].len() == 4
        && parts
            .iter()
            .all(|part| part.chars().all(|c| c.is_ascii_digit()))
    {
        let year = parts[0].parse::<i32>().ok()?;
        let month = parts[1].parse::<u32>().ok()?;
        return range_for_date_parts(year, month, 1, DatePrecision::Month);
    }

    if parts.len() == 3
        && parts[0].len() == 4
        && parts
            .iter()
            .all(|part| part.chars().all(|c| c.is_ascii_digit()))
    {
        let year = parts[0].parse::<i32>().ok()?;
        let month = parts[1].parse::<u32>().ok()?;
        let day = parts[2].parse::<u32>().ok()?;
        return range_for_date_parts(year, month, day, DatePrecision::Day);
    }

    parse_named_date(input)
}

#[derive(Clone, Copy, Debug)]
enum DatePrecision {
    Year,
    Month,
    Day,
}

fn range_for_date_parts(
    year: i32,
    month: u32,
    day: u32,
    precision: DatePrecision,
) -> Option<DateRange> {
    let start_date = NaiveDate::from_ymd_opt(year, month, day)?;
    let end_date = match precision {
        DatePrecision::Year => NaiveDate::from_ymd_opt(year + 1, 1, 1)?,
        DatePrecision::Month => {
            if month == 12 {
                NaiveDate::from_ymd_opt(year + 1, 1, 1)?
            } else {
                NaiveDate::from_ymd_opt(year, month + 1, 1)?
            }
        }
        DatePrecision::Day => start_date.checked_add_signed(Duration::days(1))?,
    };

    let start = Utc.from_utc_datetime(&start_date.and_hms_opt(0, 0, 0)?);
    let end = Utc.from_utc_datetime(
        &end_date
            .and_hms_opt(0, 0, 0)?
            .checked_sub_signed(Duration::seconds(1))?,
    );

    Some(DateRange { start, end })
}

fn parse_named_date(input: &str) -> Option<DateRange> {
    const FORMATS: &[&str] = &["%B %e, %Y", "%b %e, %Y", "%e %B %Y", "%e %b %Y"];

    FORMATS.iter().find_map(|format| {
        let date = NaiveDate::parse_from_str(input, format).ok()?;
        range_for_date_parts(date.year(), date.month(), date.day(), DatePrecision::Day)
    })
}

fn parse_unix_timestamp(input: &str) -> Option<DateTime<Utc>> {
    let input = input.trim();
    if let Some((seconds, fraction)) = input.split_once('.') {
        let seconds = seconds.parse::<i64>().ok()?;
        let mut nanos = fraction
            .chars()
            .take(9)
            .filter(|c| c.is_ascii_digit())
            .collect::<String>();
        if nanos.is_empty() || nanos.len() != fraction.len().min(9) {
            return None;
        }
        while nanos.len() < 9 {
            nanos.push('0');
        }
        return DateTime::<Utc>::from_timestamp(seconds, nanos.parse::<u32>().ok()?);
    }

    let without_sign = input.strip_prefix('-').unwrap_or(input);
    if without_sign.is_empty() || !without_sign.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let value = input.parse::<i128>().ok()?;
    let magnitude_len = without_sign.len();
    let (seconds, nanos) = match magnitude_len {
        0..=10 => (value, 0),
        11..=13 => (value / 1_000, (value % 1_000).abs() * 1_000_000),
        14..=16 => (value / 1_000_000, (value % 1_000_000).abs() * 1_000),
        17..=19 => (value / 1_000_000_000, (value % 1_000_000_000).abs()),
        _ => return None,
    };

    DateTime::<Utc>::from_timestamp(seconds as i64, nanos as u32)
}

fn rewrite_timezone_abbreviations(input: &str) -> String {
    input
        .split_whitespace()
        .map(|token| timezone_offset(token).unwrap_or(token).to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn timezone_offset(token: &str) -> Option<&'static str> {
    match token.trim_matches(',') {
        "Z" | "UT" | "UTC" | "GMT" => Some("+0000"),
        "EST" => Some("-0500"),
        "EDT" => Some("-0400"),
        "CST" => Some("-0600"),
        "CDT" => Some("-0500"),
        "MST" => Some("-0700"),
        "MDT" => Some("-0600"),
        "PST" => Some("-0800"),
        "PDT" => Some("-0700"),
        "CET" => Some("+0100"),
        "CEST" => Some("+0200"),
        "BST" => Some("+0100"),
        "IST" => Some("+0530"),
        "JST" => Some("+0900"),
        "AEST" => Some("+1000"),
        "AEDT" => Some("+1100"),
        _ => None,
    }
}

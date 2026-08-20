use crate::types::FeedItem;
use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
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

/// What a date string cannot say on its own.
///
/// Two feed date ambiguities have no answer inside the text itself: `IST` is
/// +05:30, +01:00, or +02:00 depending on who published it, and `2 hours ago`
/// means nothing without a reference instant. Supplying both here keeps the
/// parser a pure function of its inputs, so tests can pin the clock instead of
/// racing it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DateContext<'a> {
    /// Country code of the feed's source URL, used to settle timezone
    /// abbreviations that several regions share. `None` keeps the defaults
    /// documented on [`named_timezone_offset`].
    region: Option<&'a str>,
    /// Instant that `now`, `yesterday`, and `2 hours ago` are measured from.
    now: DateTime<Utc>,
}

impl<'a> DateContext<'a> {
    /// Context for text typed by a user, such as a date filter bound.
    pub(crate) fn current() -> Self {
        Self {
            region: None,
            now: Utc::now(),
        }
    }

    /// Context for dates read out of a feed fetched from `source_url`.
    pub(crate) fn for_feed(source_url: &'a str) -> Self {
        Self {
            region: url_region(source_url),
            now: Utc::now(),
        }
    }

    /// Context with a pinned clock, so relative dates are testable.
    #[cfg(test)]
    pub(crate) fn with_now(now: DateTime<Utc>) -> Self {
        Self { region: None, now }
    }
}

/// Country code from a feed URL's host, when it has one.
///
/// Only two letter suffixes count: `.com` and `.org` say nothing about where a
/// publisher sits, while `.de` or `.in` do.
fn url_region(url: &str) -> Option<&str> {
    let host = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = host.split(['/', '?', '#']).next()?;
    let host = host.rsplit_once('@').map_or(host, |(_, rest)| rest);
    let host = host.split(':').next()?;
    let suffix = host.rsplit('.').next()?;

    (suffix.len() == 2 && suffix.chars().all(|c| c.is_ascii_alphabetic())).then_some(suffix)
}

pub(crate) fn format_datetime(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Point-in-time reading of a date string taken straight from a feed document.
///
/// Registered as `feed_rs`' timestamp parser so every feed dialect (RSS 0.9x,
/// RSS 1.0, RSS 2.0, Atom, and JSON Feed) shares the tolerant handling below.
/// The default parser only cleans up a handful of RFC-2822 quirks before
/// handing the text to chrono, which rejects spellings that are common in the
/// wild - most visibly the `CEST` style timezone abbreviations several European
/// publishers emit, and dates that carry no timezone at all.
pub(crate) fn parse_feed_timestamp(input: &str, context: DateContext<'_>) -> Option<DateTime<Utc>> {
    parse_date_range_with(input, context)
        .ok()
        .map(|range| range.start)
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
    parse_date_range_with(input, DateContext::current())
}

/// Resolve date text, trying the cheapest readings first.
///
/// The text as written gets chrono's own parsers before anything else, so a
/// well-formed date never pays for the rewriting below and can never be changed
/// by it. Only once every direct reading has failed is the text normalized and
/// the cascade run again.
pub(crate) fn parse_date_range_with(
    input: &str,
    context: DateContext<'_>,
) -> Result<DateRange, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Date value is empty".to_string());
    }

    if let Some(range) = parse_date_precision_range(input) {
        return Ok(range);
    }

    if let Some(date) = parse_datetime_candidate(input) {
        return Ok(instant(date));
    }

    if let Some(range) = parse_relative_date_range(input, context) {
        return Ok(range);
    }

    if let Some(date) = parse_unix_timestamp(input) {
        return Ok(instant(date));
    }

    let normalized = normalize_feed_date_text(input, context);

    if let Some(range) = parse_date_precision_range(&normalized) {
        return Ok(range);
    }

    parse_datetime_candidate(&normalized)
        .or_else(|| parse_zone_database_datetime(&normalized))
        .or_else(|| parse_assuming_utc_for_unknown_timezone(&normalized))
        .map(instant)
        .ok_or_else(|| format!("Could not parse release date '{input}'"))
}

fn instant(date: DateTime<Utc>) -> DateRange {
    DateRange {
        start: date,
        end: date,
    }
}

/// Resolve a trailing zone database name, as in `... 12:34:56 Europe/Berlin`.
///
/// Unlike the abbreviations in [`named_timezone_offset`], these names carry no
/// offset of their own - the zone's rules decide it, and the answer depends on
/// the date. `Europe/Berlin` is +01:00 in January and +02:00 in July, so the
/// offset is looked up at the timestamp being parsed. Reached only after the
/// abbreviation table has had its turn, so the literal reading of `CET` still
/// wins over the zone of the same name.
fn parse_zone_database_datetime(input: &str) -> Option<DateTime<Utc>> {
    let (head, zone) = input.trim().rsplit_once(' ')?;
    let zone: Tz = zone.parse().ok()?;
    let naive = parse_naive_datetime(head)?;

    zone.from_local_datetime(&naive)
        // A local time inside the "spring forward" gap does not exist and one
        // inside the "fall back" overlap happens twice; take the first reading
        // rather than dropping the date.
        .earliest()
        .or_else(|| zone.from_local_datetime(&naive).latest())
        .map(|date| date.with_timezone(&Utc))
}

fn parse_datetime_candidate(input: &str) -> Option<DateTime<Utc>> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    DateTime::parse_from_rfc3339(input)
        .or_else(|_| DateTime::parse_from_rfc2822(input))
        .map(|date| date.with_timezone(&Utc))
        .ok()
        .or_else(|| parse_http_date_to_utc(input))
        .or_else(|| parse_offset_datetime(input))
        .or_else(|| parse_naive_datetime_as_utc(input))
}

/// Last resort for dates whose trailing timezone label neither
/// [`named_timezone_offset`] nor the bundled zone database recognizes.
///
/// Reading the wall-clock time as UTC can be off by the zone's real offset, but
/// a slightly shifted release date still sorts and filters, whereas a missing
/// one drops the item out of every date window.
fn parse_assuming_utc_for_unknown_timezone(input: &str) -> Option<DateTime<Utc>> {
    let (head, label) = input.trim().rsplit_once(' ')?;

    looks_like_timezone_label(label)
        .then(|| parse_datetime_candidate(head))
        .flatten()
}

/// Whether a trailing token reads as the name of a timezone.
///
/// Deliberately narrow: it has to start with a letter, so numeric offsets, bare
/// years, and clock times are left for the parsers that can actually read them.
fn looks_like_timezone_label(label: &str) -> bool {
    let label = label.trim_matches(|c| c == '(' || c == ')');

    if label.len() > 40
        || label.eq_ignore_ascii_case("am")
        || label.eq_ignore_ascii_case("pm")
        || !label.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        return false;
    }

    label
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

/// Read a date stated as an offset from now, such as `2 hours ago`.
///
/// Feeds do this occasionally, and it is a natural way to write a filter bound
/// (`released_from: "7 days ago"`). Day names resolve to whole days, matching
/// how `2026-06-04` covers its whole day; everything else is a single instant.
fn parse_relative_date_range(input: &str, context: DateContext<'_>) -> Option<DateRange> {
    let text = collapse_whitespace(input).to_lowercase();
    let now = context.now;

    match text.as_str() {
        "now" | "just now" | "right now" => return Some(instant(now)),
        "today" => return day_range(now, 0),
        "yesterday" => return day_range(now, -1),
        "tomorrow" => return day_range(now, 1),
        _ => {}
    }

    // "about 2 hours ago" and "~2 hours ago" mean the same as "2 hours ago".
    let mut tokens: Vec<&str> = text
        .split(' ')
        .map(|token| token.trim_start_matches('~'))
        .filter(|token| {
            !token.is_empty()
                && !matches!(
                    *token,
                    "about" | "approximately" | "around" | "roughly" | "over" | "almost" | "nearly"
                )
        })
        .collect();

    if tokens.first() == Some(&"posted") || tokens.first() == Some(&"published") {
        tokens.remove(0);
    }

    let (amount, unit, backwards) = match tokens.as_slice() {
        [amount, unit, "ago"] => (relative_amount(amount)?, *unit, true),
        [fused, "ago"] => split_fused_amount(fused)?,
        ["in", amount, unit] => (relative_amount(amount)?, *unit, false),
        ["last" | "past" | "previous", unit] => (1, *unit, true),
        ["next" | "coming", unit] => (1, *unit, false),
        _ => return None,
    };

    shift_from(now, amount, unit, backwards).map(instant)
}

fn day_range(now: DateTime<Utc>, offset_days: i64) -> Option<DateRange> {
    let date = now
        .date_naive()
        .checked_add_signed(Duration::try_days(offset_days)?)?;

    range_for_date_parts(date.year(), date.month(), date.day(), DatePrecision::Day)
}

fn relative_amount(token: &str) -> Option<u32> {
    match token {
        "a" | "an" | "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        _ => token.parse::<u32>().ok(),
    }
}

/// Split the compact `2h` / `30m` spelling into its number and unit.
fn split_fused_amount(token: &str) -> Option<(u32, &str, bool)> {
    let split = token.find(|c: char| !c.is_ascii_digit())?;
    let (amount, unit) = token.split_at(split);

    Some((amount.parse().ok()?, unit, true))
}

fn shift_from(
    now: DateTime<Utc>,
    amount: u32,
    unit: &str,
    backwards: bool,
) -> Option<DateTime<Utc>> {
    let months = match unit {
        "mo" | "mon" | "mos" | "month" | "months" => Some(amount),
        "y" | "yr" | "yrs" | "year" | "years" => amount.checked_mul(12),
        _ => None,
    };

    if let Some(months) = months {
        let months = Months::new(months);
        return if backwards {
            now.checked_sub_months(months)
        } else {
            now.checked_add_months(months)
        };
    }

    let amount = i64::from(amount);
    let span = match unit {
        "s" | "sec" | "secs" | "second" | "seconds" => Duration::try_seconds(amount),
        "m" | "min" | "mins" | "minute" | "minutes" => Duration::try_minutes(amount),
        "h" | "hr" | "hrs" | "hour" | "hours" => Duration::try_hours(amount),
        "d" | "day" | "days" => Duration::try_days(amount),
        "w" | "wk" | "wks" | "week" | "weeks" => Duration::try_weeks(amount),
        _ => None,
    }?;

    if backwards {
        now.checked_sub_signed(span)
    } else {
        now.checked_add_signed(span)
    }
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

/// How a date string opens, used to pick which format family can match it.
///
/// chrono re-reads a format string on every `parse_from_str`, so running the
/// whole list against every input costs far more than the parse itself. The
/// shape rules out most of the list up front.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DateShape {
    /// `2026-06-04...`, `2026/06/04...`, `20260604T...`
    YearFirst,
    /// `04 Jun 2026...`
    DayFirst,
    /// `Jun 04 2026...`, `June 4, 2026...`
    MonthFirst,
    Unknown,
}

fn date_shape(input: &str) -> DateShape {
    let mut characters = input.chars();
    match characters.next() {
        Some(first) if first.is_ascii_digit() => {
            let digits = 1 + characters.take_while(char::is_ascii_digit).count();
            match digits {
                1..=2 => DateShape::DayFirst,
                4.. => DateShape::YearFirst,
                _ => DateShape::Unknown,
            }
        }
        Some(first) if first.is_alphabetic() => DateShape::MonthFirst,
        _ => DateShape::Unknown,
    }
}

fn parse_offset_datetime(input: &str) -> Option<DateTime<Utc>> {
    const YEAR_FIRST: &[&str] = &[
        "%Y-%m-%dT%H:%M:%S%.f%z",
        "%Y-%m-%dT%H:%M:%S%.f %z",
        "%Y-%m-%dT%H:%M%z",
        "%Y-%m-%d %H:%M:%S%.f%z",
        "%Y-%m-%d %H:%M:%S%.f %:z",
        "%Y-%m-%d %H:%M:%S%.f %z",
        "%Y-%m-%d %H:%M %z",
        "%Y/%m/%d %H:%M:%S%.f %:z",
        "%Y/%m/%d %H:%M:%S%.f %z",
        "%Y%m%dT%H%M%S%z",
    ];
    const DAY_FIRST: &[&str] = &[
        "%d %b %Y %H:%M:%S %z",
        "%e %b %Y %H:%M:%S %z",
        "%d %b %Y %H:%M %z",
        "%e %b %Y %H:%M %z",
    ];
    const MONTH_FIRST: &[&str] = &[
        "%a, %d %b %Y %H:%M:%S %z",
        "%a, %e %b %Y %H:%M:%S %z",
        "%b %d %Y %H:%M:%S %z",
        "%a %b %e %H:%M:%S %z %Y",
        "%a %b %d %H:%M:%S %z %Y",
    ];

    formats_for(input, YEAR_FIRST, DAY_FIRST, MONTH_FIRST)
        .iter()
        .find_map(|format| {
            DateTime::parse_from_str(input, format)
                .map(|date| date.with_timezone(&Utc))
                .ok()
        })
}

/// The format family matching `input`'s shape, or everything when it has none.
fn formats_for<'a>(
    input: &str,
    year_first: &'a [&'static str],
    day_first: &'a [&'static str],
    month_first: &'a [&'static str],
) -> &'a [&'static str] {
    match date_shape(input) {
        DateShape::YearFirst => year_first,
        DateShape::DayFirst => day_first,
        DateShape::MonthFirst => month_first,
        DateShape::Unknown => &[],
    }
}

/// Dates that carry no timezone at all are read as UTC, matching how RFC 2822
/// asks readers to treat the `-0000` "offset unknown" marker.
fn parse_naive_datetime_as_utc(input: &str) -> Option<DateTime<Utc>> {
    parse_naive_datetime(input).map(|date| Utc.from_utc_datetime(&date))
}

fn parse_naive_datetime(input: &str) -> Option<NaiveDateTime> {
    const YEAR_FIRST: &[&str] = &[
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S%.f",
        "%Y/%m/%d %H:%M",
        "%Y%m%dT%H%M%S",
        "%Y%m%dT%H%M%SZ",
        "%Y-%m-%d %I:%M:%S %p",
        "%Y-%m-%d %I:%M %p",
    ];
    const DAY_FIRST: &[&str] = &[
        "%d %b %Y %H:%M:%S",
        "%e %b %Y %H:%M:%S",
        "%d %b %Y %H:%M",
        "%e %b %Y %H:%M",
        "%d %b %Y %I:%M:%S %p",
    ];
    const MONTH_FIRST: &[&str] = &[
        "%b %d %Y %H:%M:%S",
        "%B %e, %Y %H:%M:%S",
        "%b %e, %Y %H:%M:%S",
        "%B %e, %Y %I:%M:%S %p",
        "%b %e, %Y %I:%M:%S %p",
        "%B %e, %Y %I:%M %p",
        "%b %e, %Y %I:%M %p",
    ];

    formats_for(input, YEAR_FIRST, DAY_FIRST, MONTH_FIRST)
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(input, format).ok())
}

fn parse_date_precision_range(input: &str) -> Option<DateRange> {
    let normalized = input.trim().replace('/', "-");
    let parts: Vec<&str> = normalized.split('-').collect();

    if parts.len() == 1 && parts[0].len() == 4 && parts[0].chars().all(|c| c.is_ascii_digit()) {
        let year = parts[0].parse::<i32>().ok()?;
        return range_for_date_parts(year, 1, 1, DatePrecision::Year);
    }

    if parts.len() == 1 {
        if let Some(range) = parse_compact_date(parts[0]) {
            return Some(range);
        }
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

/// Basic-format ISO dates such as `20260604`.
///
/// The shape is indistinguishable from a Unix timestamp, so it is only accepted
/// for years a feed could plausibly carry. Ten digit epoch seconds, the form
/// feeds actually use, are longer and stay on the timestamp path.
fn parse_compact_date(input: &str) -> Option<DateRange> {
    if input.len() != 8 || !input.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let year = input[0..4].parse::<i32>().ok()?;
    if !(1583..=2999).contains(&year) {
        return None;
    }

    let month = input[4..6].parse::<u32>().ok()?;
    let day = input[6..8].parse::<u32>().ok()?;
    range_for_date_parts(year, month, day, DatePrecision::Day)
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
    const YEAR_FIRST: &[&str] = &[];
    const DAY_FIRST: &[&str] = &["%e %B %Y", "%e %b %Y", "%d.%m.%Y"];
    const MONTH_FIRST: &[&str] = &["%B %e, %Y", "%b %e, %Y", "%B %e %Y", "%b %e %Y"];

    formats_for(input, YEAR_FIRST, DAY_FIRST, MONTH_FIRST)
        .iter()
        .find_map(|format| {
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

/// Rewrite a feed date into the vocabulary chrono understands.
///
/// Only reached after the text as written has already failed to parse, so every
/// rule here is additive: it turns spellings feeds actually publish into
/// equivalent ones, and never changes a date that was readable to begin with.
fn normalize_feed_date_text(input: &str, context: DateContext<'_>) -> String {
    let expanded = expand_cjk_date_markers(input);
    let collapsed = collapse_whitespace(&expanded);
    let body = strip_leading_weekday(strip_trailing_comment(&collapsed));

    body.split(' ')
        .map(|token| normalize_date_token(token, context))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Turn `2026年8月20日 16時11分18秒` into `2026-8-20 16:11:18`.
///
/// CJK dates mark each field with a character instead of separating them, so
/// the markers are swapped for the separators chrono expects.
fn expand_cjk_date_markers(input: &str) -> String {
    if !input.contains(['年', '月', '日', '時', '分', '秒', '时']) {
        return input.to_string();
    }

    let mut expanded = String::with_capacity(input.len());
    for character in input.chars() {
        match character {
            '年' | '月' => expanded.push('-'),
            '時' | '时' | '分' => expanded.push(':'),
            '日' => expanded.push(' '),
            '秒' => {}
            _ => expanded.push(character),
        }
    }

    // The day and second markers are terminators, so they can leave a dangling
    // separator behind: "2026-8-20 " and "16:11:18".
    expanded.trim_end_matches([':', '-', ' ']).to_string()
}

fn collapse_whitespace(input: &str) -> String {
    input
        .split(|c: char| c.is_whitespace() || c == '\u{feff}')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Drop an RFC-2822 style trailing comment, as in `... +0200 (CEST)`.
fn strip_trailing_comment(input: &str) -> &str {
    let trimmed = input.trim_end();
    match trimmed.strip_suffix(')').and_then(|_| trimmed.rfind('(')) {
        Some(start) => trimmed[..start].trim_end(),
        None => trimmed,
    }
}

/// Remove the leading day name so localized weekdays stop blocking the parse.
///
/// chrono only knows English day names, and the day name is redundant with the
/// date anyway - feeds regularly disagree with their own calendar there.
fn strip_leading_weekday(input: &str) -> &str {
    let Some((first, rest)) = input.split_once(' ') else {
        return input;
    };

    let name = first.trim_end_matches([',', '.']);
    if name.is_empty() || !name.chars().all(char::is_alphabetic) {
        return input;
    }

    // "Thu, 04 Jun 2026 ..." - the comma marks the day name unambiguously.
    if first.ends_with(',') {
        return rest;
    }

    // "Thu 04 Jun 2026 ..." - without the comma, only strip when a day number
    // and a month name follow, so "June 4, 2026" keeps its month.
    let mut following = rest.split(' ');
    let day = following
        .next()
        .unwrap_or_default()
        .trim_end_matches(['.', ',']);
    let month = following
        .next()
        .unwrap_or_default()
        .trim_end_matches(['.', ',']);
    let looks_like_day_then_month = (1..=2).contains(&day.len())
        && day.chars().all(|c| c.is_ascii_digit())
        && !month.is_empty()
        && month.chars().all(char::is_alphabetic);

    if looks_like_day_then_month {
        rest
    } else {
        input
    }
}

fn normalize_date_token(token: &str, context: DateContext<'_>) -> String {
    let core = token.trim_end_matches([',', '.']);
    if core.is_empty() {
        return token.to_string();
    }

    if let Some(month) = english_month_abbreviation(core) {
        return month.to_string();
    }

    if let Some(offset) = named_timezone_offset(core, context.region) {
        return offset.to_string();
    }

    if let Some(offset) = prefixed_utc_offset(core) {
        return offset;
    }

    // RFC 2822 spells "offset unknown" as -0000, which chrono rejects.
    if core == "-0000" {
        return "+0000".to_string();
    }

    // ISO 8601 allows a comma as the decimal separator; chrono only reads a dot.
    if let Some(token) = decimal_comma_to_dot(core) {
        return token;
    }

    if core.chars().all(|c| c.is_ascii_digit()) {
        return core.to_string();
    }

    normalize_time_token(core)
}

/// Rewrite `12:34:56,123` into `12:34:56.123`, leaving list commas such as the
/// one in `Jun 4, 2026` alone by requiring digits on both sides.
fn decimal_comma_to_dot(token: &str) -> Option<String> {
    let bytes = token.as_bytes();
    let positions: Vec<usize> = token
        .char_indices()
        .filter(|(index, c)| {
            *c == ','
                && *index > 0
                && bytes[index - 1].is_ascii_digit()
                && bytes.get(index + 1).is_some_and(u8::is_ascii_digit)
        })
        .map(|(index, _)| index)
        .collect();

    if positions.is_empty() {
        return None;
    }

    let mut rewritten = token.to_string();
    for index in positions {
        rewritten.replace_range(index..index + 1, ".");
    }
    Some(rewritten)
}

/// Pad single digit hours and fold the `24:xx` spelling of midnight, both of
/// which appear in feeds and neither of which chrono accepts.
fn normalize_time_token(token: &str) -> String {
    let Some((hour, rest)) = token.split_once(':') else {
        return token.to_string();
    };

    if hour.is_empty() || !hour.chars().all(|c| c.is_ascii_digit()) {
        return token.to_string();
    }

    let hour = match hour {
        "24" => "00".to_string(),
        _ if hour.len() == 1 => format!("0{hour}"),
        _ => hour.to_string(),
    };

    format!("{hour}:{rest}")
}

/// Read `GMT+2`, `UTC+02:00`, and friends as a plain numeric offset.
fn prefixed_utc_offset(token: &str) -> Option<String> {
    let upper = token.to_ascii_uppercase();
    let rest = ["UTC", "GMT", "UT"]
        .into_iter()
        .find_map(|prefix| upper.strip_prefix(prefix))?;

    let (sign, digits) = rest.split_at_checked(1)?;
    if sign != "+" && sign != "-" {
        return None;
    }

    let digits: String = digits.chars().filter(|c| c.is_ascii_digit()).collect();
    let (hours, minutes) = match digits.len() {
        1 | 2 => (digits.parse::<u32>().ok()?, 0),
        3 => (digits[0..1].parse().ok()?, digits[1..3].parse().ok()?),
        4 => (digits[0..2].parse().ok()?, digits[2..4].parse().ok()?),
        _ => return None,
    };

    (hours <= 14 && minutes <= 59).then(|| format!("{sign}{hours:02}{minutes:02}"))
}

fn english_month_abbreviation(token: &str) -> Option<&'static str> {
    let key = token.to_lowercase();
    MONTH_NAMES
        .iter()
        .find_map(|(name, month)| (*name == key).then_some(*month))
}

/// Month spellings chrono's English-only `%b`/`%B` cannot read.
///
/// Feeds are supposed to use the English abbreviations, so this table only
/// covers the localized and long forms that publishers substitute in practice.
const MONTH_NAMES: &[(&str, &str)] = &[
    ("january", "Jan"),
    ("januar", "Jan"),
    ("januari", "Jan"),
    ("janvier", "Jan"),
    ("janv", "Jan"),
    ("janeiro", "Jan"),
    ("enero", "Jan"),
    ("ene", "Jan"),
    ("gennaio", "Jan"),
    ("gen", "Jan"),
    ("stycznia", "Jan"),
    ("styczeń", "Jan"),
    ("sty", "Jan"),
    ("february", "Feb"),
    ("februar", "Feb"),
    ("februari", "Feb"),
    ("février", "Feb"),
    ("fevrier", "Feb"),
    ("févr", "Feb"),
    ("fevr", "Feb"),
    ("febrero", "Feb"),
    ("febbraio", "Feb"),
    ("fevereiro", "Feb"),
    ("fev", "Feb"),
    ("lutego", "Feb"),
    ("luty", "Feb"),
    ("lut", "Feb"),
    ("march", "Mar"),
    ("märz", "Mar"),
    ("maerz", "Mar"),
    ("mär", "Mar"),
    ("mrz", "Mar"),
    ("mars", "Mar"),
    ("marts", "Mar"),
    ("marzo", "Mar"),
    ("março", "Mar"),
    ("marco", "Mar"),
    ("maart", "Mar"),
    ("mrt", "Mar"),
    ("marca", "Mar"),
    ("marzec", "Mar"),
    ("april", "Apr"),
    ("aprile", "Apr"),
    ("avril", "Apr"),
    ("avr", "Apr"),
    ("abril", "Apr"),
    ("abr", "Apr"),
    ("kwietnia", "Apr"),
    ("kwiecień", "Apr"),
    ("kwi", "Apr"),
    ("may", "May"),
    ("mai", "May"),
    ("mayo", "May"),
    ("maggio", "May"),
    ("mag", "May"),
    ("maio", "May"),
    ("mei", "May"),
    ("maj", "May"),
    ("maja", "May"),
    ("june", "Jun"),
    ("juni", "Jun"),
    ("juin", "Jun"),
    ("junio", "Jun"),
    ("giugno", "Jun"),
    ("giu", "Jun"),
    ("junho", "Jun"),
    ("czerwca", "Jun"),
    ("czerwiec", "Jun"),
    ("cze", "Jun"),
    ("july", "Jul"),
    ("juli", "Jul"),
    ("juillet", "Jul"),
    ("juil", "Jul"),
    ("julio", "Jul"),
    ("luglio", "Jul"),
    ("lug", "Jul"),
    ("julho", "Jul"),
    ("lipca", "Jul"),
    ("lipiec", "Jul"),
    ("lip", "Jul"),
    ("august", "Aug"),
    ("augusti", "Aug"),
    ("augustus", "Aug"),
    ("août", "Aug"),
    ("aout", "Aug"),
    ("agosto", "Aug"),
    ("ago", "Aug"),
    ("sierpnia", "Aug"),
    ("sierpień", "Aug"),
    ("sie", "Aug"),
    ("september", "Sep"),
    ("septembre", "Sep"),
    ("sept", "Sep"),
    ("septiembre", "Sep"),
    ("setiembre", "Sep"),
    ("settembre", "Sep"),
    ("setembro", "Sep"),
    ("set", "Sep"),
    ("września", "Sep"),
    ("wrzesień", "Sep"),
    ("wrz", "Sep"),
    ("october", "Oct"),
    ("oktober", "Oct"),
    ("okt", "Oct"),
    ("octobre", "Oct"),
    ("octubre", "Oct"),
    ("ottobre", "Oct"),
    ("ott", "Oct"),
    ("outubro", "Oct"),
    ("out", "Oct"),
    ("października", "Oct"),
    ("październik", "Oct"),
    ("november", "Nov"),
    ("novembre", "Nov"),
    ("noviembre", "Nov"),
    ("novembro", "Nov"),
    ("listopada", "Nov"),
    ("listopad", "Nov"),
    ("lis", "Nov"),
    ("december", "Dec"),
    ("desember", "Dec"),
    ("dezember", "Dec"),
    ("dez", "Dec"),
    ("décembre", "Dec"),
    ("decembre", "Dec"),
    ("déc", "Dec"),
    ("diciembre", "Dec"),
    ("dicembre", "Dec"),
    ("dic", "Dec"),
    ("dezembro", "Dec"),
    ("grudnia", "Dec"),
    ("grudzień", "Dec"),
    ("gru", "Dec"),
    // Czech. Croatian and Slovene reuse several of these stems for different
    // months ("listopad" is November here and October there), so those two
    // languages are deliberately left out rather than guessed at.
    ("ledna", "Jan"),
    ("leden", "Jan"),
    ("února", "Feb"),
    ("únor", "Feb"),
    ("března", "Mar"),
    ("březen", "Mar"),
    ("dubna", "Apr"),
    ("duben", "Apr"),
    ("května", "May"),
    ("květen", "May"),
    ("června", "Jun"),
    ("červen", "Jun"),
    ("července", "Jul"),
    ("červenec", "Jul"),
    ("srpna", "Aug"),
    ("srpen", "Aug"),
    ("září", "Sep"),
    ("října", "Oct"),
    ("říjen", "Oct"),
    ("listopadu", "Nov"),
    ("prosince", "Dec"),
    ("prosinec", "Dec"),
    // Hungarian.
    ("január", "Jan"),
    ("február", "Feb"),
    ("március", "Mar"),
    ("április", "Apr"),
    ("május", "May"),
    ("június", "Jun"),
    ("július", "Jul"),
    ("augusztus", "Aug"),
    ("szeptember", "Sep"),
    // Romanian.
    ("ianuarie", "Jan"),
    ("februarie", "Feb"),
    ("martie", "Mar"),
    ("aprilie", "Apr"),
    ("iunie", "Jun"),
    ("iulie", "Jul"),
    ("septembrie", "Sep"),
    ("octombrie", "Oct"),
    ("noiembrie", "Nov"),
    ("decembrie", "Dec"),
    // Finnish.
    ("tammikuuta", "Jan"),
    ("tammikuu", "Jan"),
    ("helmikuuta", "Feb"),
    ("helmikuu", "Feb"),
    ("maaliskuuta", "Mar"),
    ("maaliskuu", "Mar"),
    ("huhtikuuta", "Apr"),
    ("huhtikuu", "Apr"),
    ("toukokuuta", "May"),
    ("toukokuu", "May"),
    ("kesäkuuta", "Jun"),
    ("kesäkuu", "Jun"),
    ("heinäkuuta", "Jul"),
    ("heinäkuu", "Jul"),
    ("elokuuta", "Aug"),
    ("elokuu", "Aug"),
    ("syyskuuta", "Sep"),
    ("syyskuu", "Sep"),
    ("lokakuuta", "Oct"),
    ("lokakuu", "Oct"),
    ("marraskuuta", "Nov"),
    ("marraskuu", "Nov"),
    ("joulukuuta", "Dec"),
    ("joulukuu", "Dec"),
    // Turkish. Rust lowercases "I" to "i" rather than Turkish "ı", so the
    // dotless spellings are listed alongside the ASCII ones.
    ("ocak", "Jan"),
    ("şubat", "Feb"),
    ("mart", "Mar"),
    ("nisan", "Apr"),
    ("mayıs", "May"),
    ("mayis", "May"),
    ("haziran", "Jun"),
    ("temmuz", "Jul"),
    ("ağustos", "Aug"),
    ("eylül", "Sep"),
    ("ekim", "Oct"),
    ("kasım", "Nov"),
    ("kasim", "Nov"),
    ("aralık", "Dec"),
    ("aralik", "Dec"),
    // Indonesian and Malay.
    ("maret", "Mar"),
    ("agustus", "Aug"),
    // Russian, in both the genitive form dates use and the nominative.
    ("января", "Jan"),
    ("январь", "Jan"),
    ("февраля", "Feb"),
    ("февраль", "Feb"),
    ("марта", "Mar"),
    ("март", "Mar"),
    ("апреля", "Apr"),
    ("апрель", "Apr"),
    ("мая", "May"),
    ("май", "May"),
    ("июня", "Jun"),
    ("июнь", "Jun"),
    ("июля", "Jul"),
    ("июль", "Jul"),
    ("августа", "Aug"),
    ("август", "Aug"),
    ("сентября", "Sep"),
    ("сентябрь", "Sep"),
    ("октября", "Oct"),
    ("октябрь", "Oct"),
    ("ноября", "Nov"),
    ("ноябрь", "Nov"),
    ("декабря", "Dec"),
    ("декабрь", "Dec"),
    // Ukrainian.
    ("січня", "Jan"),
    ("січень", "Jan"),
    ("лютого", "Feb"),
    ("лютий", "Feb"),
    ("березня", "Mar"),
    ("березень", "Mar"),
    ("квітня", "Apr"),
    ("квітень", "Apr"),
    ("травня", "May"),
    ("травень", "May"),
    ("червня", "Jun"),
    ("червень", "Jun"),
    ("липня", "Jul"),
    ("липень", "Jul"),
    ("серпня", "Aug"),
    ("серпень", "Aug"),
    ("вересня", "Sep"),
    ("вересень", "Sep"),
    ("жовтня", "Oct"),
    ("жовтень", "Oct"),
    ("листопада", "Nov"),
    ("листопад", "Nov"),
    ("грудня", "Dec"),
    ("грудень", "Dec"),
    // Greek, in the genitive form dates use.
    ("ιανουαρίου", "Jan"),
    ("ιανουάριος", "Jan"),
    ("φεβρουαρίου", "Feb"),
    ("φεβρουάριος", "Feb"),
    ("μαρτίου", "Mar"),
    ("μάρτιος", "Mar"),
    ("απριλίου", "Apr"),
    ("απρίλιος", "Apr"),
    ("μαΐου", "May"),
    ("μάιος", "May"),
    ("ιουνίου", "Jun"),
    ("ιούνιος", "Jun"),
    ("ιουλίου", "Jul"),
    ("ιούλιος", "Jul"),
    ("αυγούστου", "Aug"),
    ("αύγουστος", "Aug"),
    ("σεπτεμβρίου", "Sep"),
    ("σεπτέμβριος", "Sep"),
    ("οκτωβρίου", "Oct"),
    ("οκτώβριος", "Oct"),
    ("νοεμβρίου", "Nov"),
    ("νοέμβριος", "Nov"),
    ("δεκεμβρίου", "Dec"),
    ("δεκέμβριος", "Dec"),
    // Arabic, Levantine and Gulf spellings.
    ("يناير", "Jan"),
    ("فبراير", "Feb"),
    ("مارس", "Mar"),
    ("أبريل", "Apr"),
    ("ابريل", "Apr"),
    ("مايو", "May"),
    ("يونيو", "Jun"),
    ("يوليو", "Jul"),
    ("أغسطس", "Aug"),
    ("اغسطس", "Aug"),
    ("سبتمبر", "Sep"),
    ("أكتوبر", "Oct"),
    ("اكتوبر", "Oct"),
    ("نوفمبر", "Nov"),
    ("ديسمبر", "Dec"),
];

/// Numeric offset for a named timezone.
///
/// RFC 2822 only blesses `UT`, `GMT`, and the four North American pairs, so
/// chrono rejects everything else - including the `CEST` that German feeds
/// publish year round. Abbreviations that several zones share are resolved to
/// the reading feeds use most: `IST` as India, `CST` as US Central, `BST` as
/// British Summer. Zone names without a daylight marker (`ET`, `PT`) resolve to
/// standard time and can therefore be an hour off during summer.
fn named_timezone_offset(token: &str, region: Option<&str>) -> Option<&'static str> {
    let token = token.trim_matches(|c: char| c == ',' || c == '.' || c == '(' || c == ')');
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }

    let token = token.to_ascii_uppercase();
    if let Some(offset) = regional_timezone_offset(&token, region) {
        return Some(offset);
    }

    Some(match token.as_str() {
        "Z" | "ZULU" | "UT" | "UTC" | "UCT" | "GMT" | "WET" | "WEZ" => "+0000",
        "BST" | "WEST" | "CET" | "MET" | "MEZ" | "WAT" => "+0100",
        "CEST" | "MEST" | "MESZ" | "EET" | "SAST" | "CAT" => "+0200",
        "EEST" | "MSK" | "EAT" => "+0300",
        "MSD" | "GST" => "+0400",
        "PKT" => "+0500",
        "IST" => "+0530",
        "NPT" => "+0545",
        "ICT" | "WIB" => "+0700",
        "SGT" | "HKT" | "MYT" | "PHT" | "WITA" | "AWST" => "+0800",
        "JST" | "KST" | "WIT" => "+0900",
        "ACST" => "+0930",
        "AEST" => "+1000",
        "ACDT" => "+1030",
        "AEDT" => "+1100",
        "NZST" => "+1200",
        "NZDT" => "+1300",
        "NST" => "-0330",
        "NDT" => "-0230",
        "ADT" | "BRT" | "ART" | "CLST" => "-0300",
        "AST" | "EDT" | "CLT" | "VET" => "-0400",
        "EST" | "ET" | "CDT" | "COT" | "PET" => "-0500",
        "CST" | "CT" | "MDT" => "-0600",
        "MST" | "MT" | "PDT" => "-0700",
        "PST" | "PT" | "AKDT" => "-0800",
        "AKST" => "-0900",
        "HDT" | "HADT" => "-0900",
        "HST" | "HAST" => "-1000",
        _ => return None,
    })
}

/// Resolve the abbreviations that mean different things in different countries,
/// using the feed URL's country code.
///
/// `IST` is the worst offender: India, Ireland, and Israel all claim it. Without
/// a country code the defaults in [`named_timezone_offset`] apply, so this only
/// ever corrects a reading, never introduces one.
fn regional_timezone_offset(token: &str, region: Option<&str>) -> Option<&'static str> {
    let region = region?;

    Some(match (token, region) {
        ("IST", "ie") => "+0100",
        ("IST", "il") | ("IDT", "il") => "+0300",
        ("CST", "cn") | ("CST", "tw") | ("CST", "hk") | ("CST", "mo") => "+0800",
        ("CST", "cu") => "-0500",
        ("CDT", "cu") => "-0400",
        ("BST", "bd") => "+0600",
        ("PST", "ph") | ("PHT", "ph") => "+0800",
        ("AST", "sa")
        | ("AST", "kw")
        | ("AST", "bh")
        | ("AST", "qa")
        | ("AST", "iq")
        | ("AST", "ye") => "+0300",
        ("WST", "ws") => "+1300",
        _ => return None,
    })
}

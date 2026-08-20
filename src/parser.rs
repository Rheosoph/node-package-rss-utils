use crate::dates::{format_datetime, parse_feed_timestamp};
use crate::discovery::{is_fetchable_http_url, normalize_feed_url};
use crate::types::{FeedItem, FeedMetadata, ParsedFeed};
use feed_rs::model::{Entry, Feed as ParsedRsFeed, Link, Text};
use std::cell::RefCell;
use std::rc::Rc;

/// Distinct unreadable date strings reported per document. A feed with a broken
/// date format repeats it on every item, so one sample of each is enough to act
/// on and keeps the warning list readable.
const MAX_REPORTED_DATE_FORMATS: usize = 5;

/// Undated items named individually before the count stands in for the rest.
const MAX_LISTED_UNDATED_ITEMS: usize = 3;

pub(crate) fn parse_feed_document(feed_body: &str, source_url: &str) -> Result<ParsedFeed, String> {
    if feed_body.trim().is_empty() {
        return Err("Feed body is empty".to_string());
    }

    let base_uri = parser_base_uri(source_url);
    let unreadable_dates = Rc::new(RefCell::new(Vec::new()));
    let recorder = Rc::clone(&unreadable_dates);
    let parser = feed_rs::parser::Builder::new()
        .base_uri(base_uri.as_deref())
        .timestamp_parser(move |text: &str| {
            let parsed = parse_feed_timestamp(text);
            if parsed.is_none() {
                record_unreadable_date(&recorder, text);
            }
            parsed
        })
        .build();
    let feed = parser
        .parse(feed_body.as_bytes())
        .map_err(|error| format!("Feed parse failed: {error}"))?;
    Ok(normalize_parsed_feed(
        feed,
        source_url,
        unreadable_dates.take(),
    ))
}

fn record_unreadable_date(recorder: &Rc<RefCell<Vec<String>>>, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }

    let mut recorded = recorder.borrow_mut();
    if recorded.len() < MAX_REPORTED_DATE_FORMATS && !recorded.iter().any(|value| value == text) {
        recorded.push(text.to_string());
    }
}

fn parser_base_uri(source_url: &str) -> Option<String> {
    let source_url = normalize_feed_url(source_url, true, true);
    is_fetchable_http_url(&source_url).then_some(source_url)
}

fn normalize_parsed_feed(
    feed: ParsedRsFeed,
    source_url: &str,
    unreadable_dates: Vec<String>,
) -> ParsedFeed {
    let mut items = Vec::with_capacity(feed.entries.len());
    let mut undated = Vec::new();

    for entry in &feed.entries {
        let item = normalize_entry(entry);
        if item.release_timestamp.is_none() {
            undated.push(item.title.clone());
        }
        items.push(item);
    }

    let mut warnings: Vec<String> = unreadable_dates
        .iter()
        .map(|value| format!("Feed date '{value}' is not in a recognized date format"))
        .collect();
    warnings.extend(undated_warnings(&undated, items.len()));

    let feed_type = format!("{:?}", feed.feed_type);
    let feed_link = preferred_link(&feed.links).map(ToOwned::to_owned);
    let source_url = optional_trimmed(source_url);
    let item_count = items.len() as u64;

    ParsedFeed {
        feed: FeedMetadata {
            id: optional_trimmed(&feed.id),
            title: text_content(feed.title.as_ref()),
            link: feed_link,
            source_url,
            description: text_content(feed.description.as_ref()),
            feed_type,
            language: feed.language,
            published: feed.published.map(format_datetime),
            updated: feed.updated.map(format_datetime),
            item_count,
        },
        items,
        warnings,
    }
}

/// Name the first few undated items, then let a count cover the rest so a feed
/// whose dates all fail does not bury the reason under one warning per item.
fn undated_warnings(undated: &[String], total: usize) -> Vec<String> {
    if undated.is_empty() {
        return Vec::new();
    }

    let mut warnings: Vec<String> = undated
        .iter()
        .take(MAX_LISTED_UNDATED_ITEMS)
        .map(|title| format!("Item '{title}' has no parseable published or updated date"))
        .collect();

    if undated.len() > warnings.len() {
        warnings.push(format!(
            "{} of {total} item(s) have no parseable published or updated date",
            undated.len()
        ));
    }

    warnings
}

fn normalize_entry(entry: &Entry) -> FeedItem {
    let published = entry.published;
    let updated = entry.updated;
    let (release_date, release_timestamp, date_source) = match published.or(updated) {
        Some(date) => (
            Some(format_datetime(date)),
            Some(date.timestamp()),
            Some(if published.is_some() {
                "published".to_string()
            } else {
                "updated".to_string()
            }),
        ),
        None => (None, None, None),
    };

    FeedItem {
        id: optional_trimmed(&entry.id),
        title: text_content(entry.title.as_ref()).unwrap_or_else(|| "Untitled".to_string()),
        link: preferred_link(&entry.links).map(ToOwned::to_owned),
        author: entry
            .authors
            .first()
            .or_else(|| entry.contributors.first())
            .and_then(|person| optional_trimmed(&person.name)),
        published: published.map(format_datetime),
        updated: updated.map(format_datetime),
        release_date,
        release_timestamp,
        date_source,
        summary: text_content(entry.summary.as_ref()),
        content: entry.content.as_ref().and_then(|content| {
            content
                .body
                .as_deref()
                .and_then(optional_trimmed)
                .or_else(|| content.src.as_ref().map(|link| link.href.clone()))
        }),
        categories: entry
            .categories
            .iter()
            .filter_map(|category| optional_trimmed(&category.term).or(category.label.clone()))
            .collect(),
    }
}

fn text_content(text: Option<&Text>) -> Option<String> {
    text.and_then(|text| optional_trimmed(&text.content))
}

fn optional_trimmed(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn preferred_link(links: &[Link]) -> Option<&str> {
    links
        .iter()
        .find(|link| {
            link.rel
                .as_deref()
                .map(|rel| rel.eq_ignore_ascii_case("alternate"))
                .unwrap_or(true)
        })
        .or_else(|| links.first())
        .map(|link| link.href.as_str())
        .filter(|href| !href.trim().is_empty())
}

use crate::dates::format_datetime;
use crate::discovery::{is_fetchable_http_url, normalize_feed_url};
use crate::types::{FeedItem, FeedMetadata, ParsedFeed};
use feed_rs::model::{Entry, Feed as ParsedRsFeed, Link, Text};

pub(crate) fn parse_feed_document(feed_body: &str, source_url: &str) -> Result<ParsedFeed, String> {
    if feed_body.trim().is_empty() {
        return Err("Feed body is empty".to_string());
    }

    let base_uri = parser_base_uri(source_url);
    let parser = feed_rs::parser::Builder::new()
        .base_uri(base_uri.as_deref())
        .build();
    let feed = parser
        .parse(feed_body.as_bytes())
        .map_err(|error| format!("Feed parse failed: {error}"))?;
    Ok(normalize_parsed_feed(feed, source_url))
}

fn parser_base_uri(source_url: &str) -> Option<String> {
    let source_url = normalize_feed_url(source_url, true, true);
    is_fetchable_http_url(&source_url).then_some(source_url)
}

fn normalize_parsed_feed(feed: ParsedRsFeed, source_url: &str) -> ParsedFeed {
    let mut warnings = Vec::new();
    let mut items = Vec::with_capacity(feed.entries.len());

    for entry in &feed.entries {
        let item = normalize_entry(entry);
        if item.release_timestamp.is_none() {
            warnings.push(format!(
                "Item '{}' has no parseable published or updated date",
                item.title
            ));
        }
        items.push(item);
    }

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

use crate::dates::{format_datetime, parse_feed_timestamp, DateContext};
use crate::discovery::{is_fetchable_http_url, normalize_feed_url};
use crate::types::{FeedItem, FeedMetadata, ParsedFeed};
use feed_rs::model::{Entry, Feed as ParsedRsFeed, FeedType, Link, Text};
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
    // Captured so ambiguous timezone abbreviations can be read the way the
    // publishing country means them.
    let feed_region = source_url.to_string();
    let parser = feed_rs::parser::Builder::new()
        .base_uri(base_uri.as_deref())
        .timestamp_parser(move |text: &str| {
            let parsed = parse_feed_timestamp(text, DateContext::for_feed(&feed_region));
            if parsed.is_none() {
                record_unreadable_date(&recorder, text);
            }
            parsed
        })
        .build();
    let feed = parser
        .parse(feed_body.as_bytes())
        .map_err(|error| format!("Feed parse failed: {error}"))?;
    let copies_published_into_updated = matches!(feed.feed_type, FeedType::RSS2);
    let mut parsed = normalize_parsed_feed(feed, source_url, unreadable_dates.take());
    if copies_published_into_updated {
        drop_copied_update_dates(&mut parsed.items);
    }
    apply_rss_update_dates(
        &mut parsed.items,
        feed_body,
        DateContext::for_feed(source_url),
    );
    parsed.warnings.extend(undated_warnings(&parsed.items));
    Ok(parsed)
}

/// Discard the publication date that feed-rs copies into `updated`.
///
/// RSS 2.0 has no update element, so feed-rs fills `updated` from `pubDate` for
/// every entry that has one. That makes a never-revised item indistinguishable
/// from a revised one and leaves `date_field: "updated"` silently filtering on
/// the publication date instead. The copy is the only thing RSS 2.0 can put
/// there, so dropping it costs nothing; [`apply_rss_update_dates`] puts back the
/// genuine value for the feeds that carry one.
fn drop_copied_update_dates(items: &mut [FeedItem]) {
    for item in items {
        if item.updated == item.published {
            item.updated = None;
        }
    }
}

/// Local names an RSS item uses for its update time, most specific first.
///
/// Neither RSS 2.0 nor RSS 1.0 has an update element, so feeds that want one
/// borrow from another vocabulary: `atom:updated`, `dcterms:modified`, or
/// `dcterms:lastModified`. feed-rs recognizes none of them.
const RSS_UPDATE_ELEMENTS: &[&str] = &["updated", "lastModified", "modified"];

/// Recover item update times that feed-rs' RSS parsers drop.
///
/// Atom and JSON feeds are unaffected: they carry no `<item>` elements, so the
/// scan below finds nothing to apply.
fn apply_rss_update_dates(items: &mut [FeedItem], feed_body: &str, context: DateContext<'_>) {
    for (item, block) in items.iter_mut().zip(rss_item_blocks(feed_body)) {
        // Items and blocks are paired by document order. A feed-rs item that was
        // skipped would shift that pairing, so each block has to name the item
        // it is being applied to before its date is trusted.
        let identifies_item = [item.id.as_deref(), item.link.as_deref()]
            .into_iter()
            .flatten()
            .any(|value| block.contains(value));
        if !identifies_item {
            continue;
        }

        let Some(updated) = RSS_UPDATE_ELEMENTS
            .iter()
            .find_map(|name| namespaced_element_text(block, name))
            .and_then(|text| parse_feed_timestamp(&unwrap_cdata(text), context))
        else {
            continue;
        };

        item.updated = Some(format_datetime(updated));
        if item.release_timestamp.is_none() {
            item.release_date = item.updated.clone();
            item.release_timestamp = Some(updated.timestamp());
            item.date_source = Some("updated".to_string());
        }
    }
}

/// The inner text of each `<item>` element, in document order.
fn rss_item_blocks(feed_body: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = feed_body;

    while let Some(start) = rest.find("<item") {
        let after = &rest[start + "<item".len()..];
        // Guard against elements that merely start with "item", such as
        // <itemContent> or <items>.
        if !after.starts_with(['>', ' ', '\t', '\n', '\r', '/']) {
            rest = after;
            continue;
        }

        let Some((_, body)) = after.split_once('>') else {
            break;
        };
        let Some(end) = body.find("</item>") else {
            break;
        };

        blocks.push(&body[..end]);
        rest = &body[end..];
    }

    blocks
}

/// Text of the first namespace-prefixed element with this local name.
///
/// The prefix is required: a bare `<updated>` is not part of any RSS element
/// set, and the Atom one is feed-rs' job.
fn namespaced_element_text<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = block;

    while let Some(open) = rest.find('<') {
        let tag_start = &rest[open + 1..];
        let tag_end = tag_start.find('>')?;
        let tag = &tag_start[..tag_end];
        let qualified_name = tag
            .split([' ', '\t', '\n', '\r', '/'])
            .next()
            .unwrap_or(tag);

        if let Some((_, local)) = qualified_name.rsplit_once(':') {
            if local.eq_ignore_ascii_case(name) && !tag.ends_with('/') {
                let content = &tag_start[tag_end + 1..];
                return content.find("</").map(|close| content[..close].trim());
            }
        }

        rest = &tag_start[tag_end..];
    }

    None
}

fn unwrap_cdata(value: &str) -> String {
    value
        .trim()
        .strip_prefix("<![CDATA[")
        .and_then(|rest| rest.strip_suffix("]]>"))
        .unwrap_or(value)
        .trim()
        .to_string()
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
    let items: Vec<FeedItem> = feed.entries.iter().map(normalize_entry).collect();

    // Undated items are reported by the caller instead of here: the RSS update
    // scan still has to run, and it can date items this pass would call undated.
    let warnings: Vec<String> = unreadable_dates
        .iter()
        .map(|value| format!("Feed date '{value}' is not in a recognized date format"))
        .collect();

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
fn undated_warnings(items: &[FeedItem]) -> Vec<String> {
    let undated: Vec<&str> = items
        .iter()
        .filter(|item| item.release_timestamp.is_none())
        .map(|item| item.title.as_str())
        .collect();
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
            "{} of {} item(s) have no parseable published or updated date",
            undated.len(),
            items.len()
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

/// Link relations that point at something other than the document itself, and so
/// must never stand in for it. `self` is the trap worth naming: an Atom feed
/// whose only `<link>` is `rel="self"` would otherwise report the feed URL as the
/// publication's home page, which `source_url` already records.
const NON_DOCUMENT_LINK_RELS: &[&str] = &[
    "self",
    "hub",
    "replies",
    "enclosure",
    "edit",
    "edit-media",
    "license",
    "payment",
    "search",
    "first",
    "last",
    "next",
    "previous",
    "prev",
];

fn preferred_link(links: &[Link]) -> Option<&str> {
    let is_document = |link: &&Link| match link.rel.as_deref() {
        // A link without a relation defaults to `alternate` in both Atom and RSS.
        None => true,
        Some(rel) => !NON_DOCUMENT_LINK_RELS
            .iter()
            .any(|excluded| rel.eq_ignore_ascii_case(excluded)),
    };

    links
        .iter()
        .find(|link| {
            link.rel
                .as_deref()
                .map(|rel| rel.eq_ignore_ascii_case("alternate"))
                .unwrap_or(true)
        })
        .or_else(|| links.iter().find(is_document))
        .map(|link| link.href.as_str())
        .filter(|href| !href.trim().is_empty())
}

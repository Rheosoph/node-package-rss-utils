use crate::dates::{item_release_timestamp, parse_optional_date_range, DateField};
use crate::types::FeedItem;
use std::collections::HashSet;

pub(crate) struct FeedItemDateFilter<'a> {
    /// Inclusive lower release-date bound. Empty means unbounded.
    pub(crate) released_from: &'a str,
    /// Inclusive upper release-date bound. Empty means unbounded.
    pub(crate) released_to: &'a str,
    /// One of `release_date`, `published`, `updated`, or `any`.
    pub(crate) date_field: &'a str,
    /// Keep items with no parseable date when at least one bound is active.
    pub(crate) include_undated: bool,
}

pub(crate) fn search_feed_items(items: Vec<FeedItem>, query: &str) -> Vec<FeedItem> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return items;
    }

    items
        .into_iter()
        .filter(|item| item_matches_query(item, &query))
        .collect()
}

pub(crate) fn filter_feed_items_by_category(
    items: Vec<FeedItem>,
    required_category: &str,
) -> Vec<FeedItem> {
    let required_category = required_category.trim().to_ascii_lowercase();
    if required_category.is_empty() {
        return items;
    }

    items
        .into_iter()
        .filter(|item| item_matches_category(item, &required_category))
        .collect()
}

pub(crate) fn filter_feed_items_by_date(
    items: Vec<FeedItem>,
    filter: FeedItemDateFilter<'_>,
) -> Result<Vec<FeedItem>, String> {
    let filter = PreparedDateFilter::new(filter)?;
    Ok(items
        .into_iter()
        .filter(|item| filter.matches(item))
        .collect())
}

pub(crate) fn dedupe_feed_items(items: Vec<FeedItem>) -> Vec<FeedItem> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item_key(item)))
        .collect()
}

pub(crate) fn limit_feed_items(items: Vec<FeedItem>, limit: usize) -> Vec<FeedItem> {
    if limit == 0 {
        items
    } else {
        items.into_iter().take(limit).collect()
    }
}

struct PreparedDateFilter {
    released_from: Option<i64>,
    released_to: Option<i64>,
    date_field: DateField,
    include_undated: bool,
}

impl PreparedDateFilter {
    fn new(filter: FeedItemDateFilter<'_>) -> Result<Self, String> {
        let released_from = parse_optional_date_range(filter.released_from)?;
        let released_to = parse_optional_date_range(filter.released_to)?;

        Ok(Self {
            released_from: released_from.map(|range| range.start.timestamp()),
            released_to: released_to.map(|range| range.end.timestamp()),
            date_field: DateField::parse(filter.date_field)?,
            include_undated: filter.include_undated,
        })
    }

    fn matches(&self, item: &FeedItem) -> bool {
        if !self.has_date_window() {
            return true;
        }

        let Some(timestamp) = item_release_timestamp(item, self.date_field) else {
            return self.include_undated;
        };

        self.released_from
            .map(|lower| timestamp >= lower)
            .unwrap_or(true)
            && self
                .released_to
                .map(|upper| timestamp <= upper)
                .unwrap_or(true)
    }

    fn has_date_window(&self) -> bool {
        self.released_from.is_some() || self.released_to.is_some()
    }
}

fn item_matches_query(item: &FeedItem, query: &str) -> bool {
    [
        Some(item.title.as_str()),
        item.link.as_deref(),
        item.summary.as_deref(),
        item.content.as_deref(),
        item.author.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|value| value.to_ascii_lowercase().contains(query))
}

fn item_matches_category(item: &FeedItem, required_category: &str) -> bool {
    item.categories
        .iter()
        .any(|category| category.trim().eq_ignore_ascii_case(required_category))
}

fn item_key(item: &FeedItem) -> String {
    for value in [
        item.id.as_deref(),
        item.link.as_deref(),
        Some(item.title.as_str()),
    ]
    .into_iter()
    .flatten()
    {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return trimmed.to_ascii_lowercase();
        }
    }

    format!(
        "{}:{}",
        item.title.trim().to_ascii_lowercase(),
        item.release_date.as_deref().unwrap_or_default()
    )
}

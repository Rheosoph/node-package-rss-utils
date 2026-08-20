//! Flow-Like RSS utility nodes.
//!
//! Node definitions live in `src/nodes`, one file per node. Shared parsing,
//! release-date handling, filtering, discovery, and formatting logic lives in
//! focused support modules so the node wrappers stay small.

use flow_like_wasm_sdk::*;

mod dates;
mod discovery;
mod feed_item_pins;
mod filtering;
mod formatting;
mod nodes;
mod parser;
mod types;

wasm_main!();

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    use crate::dates::{
        format_datetime, input_date_value_to_string, parse_date_range, parse_date_range_with,
        DateContext,
    };
    use crate::discovery::{
        extract_feed_links, is_fetchable_http_url, normalize_feed_url, resolve_url,
    };
    use crate::filtering::{
        dedupe_feed_items, filter_feed_items_by_category, filter_feed_items_by_date,
        limit_feed_items, search_feed_items, FeedItemDateFilter,
    };
    use crate::formatting::feed_item_to_markdown;
    use crate::nodes::dedupe_feed_items::DedupeFeedItemsNode;
    use crate::nodes::extract_feed_links::ExtractFeedLinksNode;
    use crate::nodes::feed_item_to_markdown::FeedItemToMarkdownNode;
    use crate::nodes::filter_feed_items_by_category::FilterFeedItemsByCategoryNode;
    use crate::nodes::filter_feed_items_by_date::FilterFeedItemsByDateNode;
    use crate::nodes::limit_feed_items::LimitFeedItemsNode;
    use crate::nodes::normalize_feed_url::NormalizeFeedUrlNode;
    use crate::nodes::parse_feed::ParseFeedNode;
    use crate::nodes::search_feed_items::SearchFeedItemsNode;
    use crate::parser::parse_feed_document;
    use crate::types::FeedItem;

    #[test]
    fn normalize_feed_url_adds_https_and_strips_fragment() {
        assert_eq!(
            normalize_feed_url(" example.com/feed.xml#top ", true, true),
            "https://example.com/feed.xml"
        );
    }

    #[test]
    fn normalize_feed_url_keeps_unresolved_root_relative_urls_relative() {
        assert_eq!(normalize_feed_url("/feed.xml#top", true, true), "/feed.xml");
    }

    #[test]
    fn normalize_feed_url_handles_localhost_with_port() {
        assert_eq!(
            normalize_feed_url("localhost:3000/feed.xml", true, true),
            "https://localhost:3000/feed.xml"
        );
    }

    #[test]
    fn normalize_node_definition() {
        let node = NormalizeFeedUrlNode.get_node();
        assert_eq!(node.name, "normalize_feed_url");
        assert_eq!(node.category, "RSS/Utilities");
        assert_eq!(node.pins.len(), 6);
    }

    #[test]
    fn parse_rss_feed_document_normalizes_release_dates() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>Release Feed</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>First Release</title>
                  <link>https://example.com/releases/1</link>
                  <guid>release-1</guid>
                  <pubDate>Thu, 04 Jun 2026 12:34:56 GMT</pubDate>
                  <category>engineering</category>
                  <description>First release body.</description>
                </item>
              </channel>
            </rss>"#,
            "https://example.com/feed.xml",
        )
        .unwrap();

        assert_eq!(feed.feed.title.as_deref(), Some("Release Feed"));
        assert_eq!(feed.items.len(), 1);
        assert_eq!(feed.items[0].id.as_deref(), Some("release-1"));
        assert_eq!(
            feed.items[0].release_date.as_deref(),
            Some("2026-06-04T12:34:56Z")
        );
        assert_eq!(feed.items[0].date_source.as_deref(), Some("published"));
    }

    #[test]
    fn parse_atom_feed_document_uses_updated_when_published_is_missing() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="utf-8"?>
            <feed xmlns="http://www.w3.org/2005/Atom">
              <title>Atom Releases</title>
              <id>https://example.com/atom</id>
              <updated>2026-06-04T15:00:00+02:00</updated>
              <entry>
                <title>Atom Item</title>
                <id>atom-1</id>
                <updated>2026-06-04T16:00:00+02:00</updated>
                <link href="https://example.com/atom/1" />
                <summary>Atom summary</summary>
              </entry>
            </feed>"#,
            "",
        )
        .unwrap();

        assert_eq!(feed.items[0].date_source.as_deref(), Some("updated"));
        assert_eq!(
            feed.items[0].release_date.as_deref(),
            Some("2026-06-04T14:00:00Z")
        );
    }

    /// bild.de and other European publishers stamp `pubDate` with `CEST`, which
    /// is not one of the timezone names RFC 2822 allows, so chrono - and with it
    /// feed-rs' default timestamp parser - drops the date and leaves every item
    /// undated.
    #[test]
    fn parse_rss_feed_document_reads_non_standard_timezone_abbreviations() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>BILD - Regional - Hamburg</title>
                <link>https://www.bild.de/feed/regional-hamburg.xml</link>
                <description />
                <lastBuildDate>Thu, 04 Jun 2026 14:34:56 CEST</lastBuildDate>
                <item>
                  <title>HSV-Fans sollen Bornauw wieder gefaehrlich machen</title>
                  <link>https://www.bild.de/sport/1</link>
                  <guid isPermaLink="false">bild-1</guid>
                  <pubDate>Thu, 04 Jun 2026 14:34:56 CEST</pubDate>
                </item>
              </channel>
            </rss>"#,
            "https://www.bild.de/rss-feeds/rss-16725492,feed=hamburg.bild.html",
        )
        .unwrap();

        let item = &feed.items[0];
        assert_eq!(item.published.as_deref(), Some("2026-06-04T12:34:56Z"));
        assert_eq!(item.release_date.as_deref(), Some("2026-06-04T12:34:56Z"));
        assert_eq!(item.release_timestamp, Some(1_780_576_496));
        assert_eq!(item.date_source.as_deref(), Some("published"));
        assert_eq!(
            feed.feed.updated.as_deref(),
            Some("2026-06-04T12:34:56Z"),
            "channel dates go through the same parser"
        );
        assert!(feed.warnings.is_empty(), "warnings: {:?}", feed.warnings);
    }

    #[test]
    fn parse_rss_feed_document_reads_dates_without_a_timezone() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>No Zone</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>Undated Zone</title>
                  <guid>zone-1</guid>
                  <pubDate>Thu, 04 Jun 2026 12:34:56</pubDate>
                </item>
              </channel>
            </rss>"#,
            "https://example.com/feed.xml",
        )
        .unwrap();

        assert_eq!(
            feed.items[0].release_date.as_deref(),
            Some("2026-06-04T12:34:56Z")
        );
    }

    /// A feed whose dates stay unreadable should say which text failed, instead
    /// of only reporting that items came out undated.
    #[test]
    fn parse_feed_document_reports_unreadable_date_text() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>Broken Dates</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>First</title>
                  <guid>broken-1</guid>
                  <pubDate>letzte Woche</pubDate>
                </item>
                <item>
                  <title>Second</title>
                  <guid>broken-2</guid>
                  <pubDate>letzte Woche</pubDate>
                </item>
              </channel>
            </rss>"#,
            "https://example.com/feed.xml",
        )
        .unwrap();

        assert!(feed.items.iter().all(|item| item.release_date.is_none()));
        assert_eq!(
            feed.warnings[0], "Feed date 'letzte Woche' is not in a recognized date format",
            "the repeated text is reported once, not once per item"
        );
        assert!(feed
            .warnings
            .iter()
            .any(|warning| warning.contains("Item 'First' has no parseable")));
    }

    /// End to end cover for the reported bug: items from a `CEST` feed used to
    /// carry no date, so every release-date window filtered them all away.
    #[test]
    fn filter_feed_items_by_date_keeps_items_from_a_cest_feed() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>Regional</title>
                <link>https://www.bild.de/feed/regional-hamburg.xml</link>
                <description />
                <item>
                  <title>Today</title>
                  <guid>cest-1</guid>
                  <pubDate>Thu, 04 Jun 2026 14:34:56 CEST</pubDate>
                </item>
                <item>
                  <title>Yesterday</title>
                  <guid>cest-2</guid>
                  <pubDate>Wed, 03 Jun 2026 14:34:56 CEST</pubDate>
                </item>
              </channel>
            </rss>"#,
            "https://www.bild.de/feed/regional-hamburg.xml",
        )
        .unwrap();

        let filtered = filter_feed_items_by_date(
            feed.items,
            FeedItemDateFilter {
                released_from: "2026-06-04",
                released_to: "2026-06-04",
                date_field: "release_date",
                include_undated: false,
            },
        )
        .unwrap();

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].title, "Today");
    }

    #[test]
    fn parse_feed_uses_source_url_as_base_uri_for_relative_feed_urls() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>Podcast</title>
                <link>https://example.com/podcast</link>
                <description>Podcast feed</description>
                <item>
                  <title>Episode 1</title>
                  <link>https://example.com/podcast/episode-1</link>
                  <guid>episode-1</guid>
                  <pubDate>Thu, 04 Jun 2026 12:34:56 GMT</pubDate>
                  <enclosure url="/media/episode-1.mp3" length="123" type="audio/mpeg" />
                </item>
              </channel>
            </rss>"#,
            "https://example.com/podcast/feed.xml",
        )
        .unwrap();

        assert_eq!(feed.items.len(), 1);
        assert_eq!(feed.items[0].title, "Episode 1");
    }

    #[test]
    fn parse_feed_node_definition() {
        let node = ParseFeedNode.get_node();
        assert_eq!(node.name, "parse_feed");
        assert_eq!(node.category, "RSS/Parsing");

        let parsed_pin = node
            .pins
            .iter()
            .find(|pin| pin.name == "parsed_feed")
            .unwrap();
        assert_eq!(parsed_pin.data_type, VariableType::Struct);
        assert_eq!(parsed_pin.enforce_schema, Some(true));

        let items_pin = node.pins.iter().find(|pin| pin.name == "items").unwrap();
        assert_eq!(items_pin.data_type, VariableType::Struct);
        assert_eq!(items_pin.value_type, Some(ValueType::Array));
    }

    #[test]
    fn extract_feed_links_resolves_and_dedupes_links() {
        let html = r#"
            <link rel="alternate" type="application/rss+xml" href="/feed.xml">
            <link rel="alternate" type="application/atom+xml" href="/feed.xml">
            <link rel="alternate" type="application/feed+json" href="/feed.json">
            <link rel="stylesheet" href="/screen.css">
        "#;

        let links = extract_feed_links(html, "https://example.com/blog/post");
        assert_eq!(
            links,
            vec![
                "https://example.com/feed.xml",
                "https://example.com/feed.json"
            ]
        );
    }

    #[test]
    fn extract_feed_links_skips_unresolved_relative_links_without_base_url() {
        let html = r#"
            <link rel="alternate" type="application/rss+xml" href="/feed.xml">
            <link rel="alternate" type="application/atom+xml" href="atom.xml">
        "#;

        assert!(extract_feed_links(html, "").is_empty());
    }

    #[test]
    fn extract_feed_links_resolves_relative_links_with_bare_base_url() {
        let html = r#"
            <link rel="alternate" type="application/rss+xml" href="/feed.xml">
            <link rel="alternate" type="application/atom+xml" href="atom.xml">
        "#;

        let links = extract_feed_links(html, "example.com/blog/post");
        assert_eq!(
            links,
            vec![
                "https://example.com/feed.xml",
                "https://example.com/blog/atom.xml"
            ]
        );
    }

    #[test]
    fn resolve_url_handles_bare_origin_base_url() {
        assert_eq!(
            resolve_url("https://example.com", "feed.xml"),
            "https://example.com/feed.xml"
        );
    }

    #[test]
    fn fetchable_http_url_requires_http_scheme_and_host() {
        assert!(is_fetchable_http_url("https://example.com/feed.xml"));
        assert!(is_fetchable_http_url("http://localhost:3000/feed.xml"));
        assert!(!is_fetchable_http_url("/feed.xml"));
        assert!(!is_fetchable_http_url("feed.xml"));
        assert!(!is_fetchable_http_url("mailto:feed@example.com"));
    }

    #[test]
    fn extract_feed_links_node_definition() {
        let node = ExtractFeedLinksNode.get_node();
        assert_eq!(node.name, "extract_feed_links");
        assert_eq!(node.category, "RSS/Discovery");

        let feed_urls_pin = node
            .pins
            .iter()
            .find(|pin| pin.name == "feed_urls")
            .unwrap();
        assert_eq!(feed_urls_pin.data_type, VariableType::String);
        assert_eq!(feed_urls_pin.value_type, Some(ValueType::Array));
    }

    #[test]
    fn date_parser_accepts_common_feed_edge_cases() {
        let cases = [
            ("2026-06-04T12:34:56Z", "2026-06-04T12:34:56Z"),
            ("2026-06-04T14:34:56+02:00", "2026-06-04T12:34:56Z"),
            ("Thu, 04 Jun 2026 12:34:56 GMT", "2026-06-04T12:34:56Z"),
            ("Thu, 4 Jun 2026 05:34:56 PDT", "2026-06-04T12:34:56Z"),
            ("2026-06-04 12:34:56 UTC", "2026-06-04T12:34:56Z"),
            ("1780576496", "2026-06-04T12:34:56Z"),
            ("1780576496000", "2026-06-04T12:34:56Z"),
            ("June 4, 2026", "2026-06-04T00:00:00Z"),
            ("Sun, 31 Dec 1899 23:59:59 GMT", "1899-12-31T23:59:59Z"),
            // Timezone abbreviations outside the short RFC 2822 list.
            ("Thu, 04 Jun 2026 14:34:56 CEST", "2026-06-04T12:34:56Z"),
            ("Thu, 04 Jun 2026 13:34:56 CET", "2026-06-04T12:34:56Z"),
            ("Thu, 04 Jun 2026 14:34:56 MESZ", "2026-06-04T12:34:56Z"),
            ("Thu, 04 Jun 2026 18:04:56 IST", "2026-06-04T12:34:56Z"),
            ("Thu, 04 Jun 2026 22:34:56 AEST", "2026-06-04T12:34:56Z"),
            ("Thu, 04 Jun 2026 12:34:56 GMT+0000", "2026-06-04T12:34:56Z"),
            ("Thu, 04 Jun 2026 14:34:56 UTC+2", "2026-06-04T12:34:56Z"),
            (
                "Thu, 04 Jun 2026 12:34:56 +0000 (UTC)",
                "2026-06-04T12:34:56Z",
            ),
            // Dates with no timezone at all are read as UTC.
            ("Thu, 04 Jun 2026 12:34:56", "2026-06-04T12:34:56Z"),
            ("2026-06-04T12:34:56", "2026-06-04T12:34:56Z"),
            ("2026-06-04 12:34", "2026-06-04T12:34:00Z"),
            // Localized weekday and month spellings.
            ("Do, 04 Juni 2026 14:34:56 MESZ", "2026-06-04T12:34:56Z"),
            ("jeu, 04 juin 2026 12:34:56 GMT", "2026-06-04T12:34:56Z"),
            ("04 giugno 2026 12:34:56 +0000", "2026-06-04T12:34:56Z"),
            // Shapes chrono rejects without cleanup.
            ("2026-06-04T14:34:56+0200", "2026-06-04T12:34:56Z"),
            ("Thu, 04 Jun 2026 5:04:56 EST", "2026-06-04T10:04:56Z"),
            ("Thu, 05 Jun 2026 24:34:56 +0000", "2026-06-05T00:34:56Z"),
            ("20260604", "2026-06-04T00:00:00Z"),
            ("04.06.2026", "2026-06-04T00:00:00Z"),
        ];

        for (input, expected) in cases {
            let parsed = parse_date_range(input).unwrap();
            assert_eq!(format_datetime(parsed.start), expected);
        }
    }

    /// `2 hours ago` has no meaning without a reference instant, so the clock is
    /// supplied by the caller and pinned here.
    #[test]
    fn date_parser_reads_dates_stated_as_an_offset_from_now() {
        let now = parse_date_range("2026-06-04T12:34:56Z").unwrap().start;
        let cases = [
            ("now", "2026-06-04T12:34:56Z"),
            ("2 hours ago", "2026-06-04T10:34:56Z"),
            ("about 2 hours ago", "2026-06-04T10:34:56Z"),
            ("~2 hours ago", "2026-06-04T10:34:56Z"),
            ("2h ago", "2026-06-04T10:34:56Z"),
            ("an hour ago", "2026-06-04T11:34:56Z"),
            ("30 minutes ago", "2026-06-04T12:04:56Z"),
            ("7 days ago", "2026-05-28T12:34:56Z"),
            ("last week", "2026-05-28T12:34:56Z"),
            ("3 months ago", "2026-03-04T12:34:56Z"),
            ("1 year ago", "2025-06-04T12:34:56Z"),
            ("in 3 days", "2026-06-07T12:34:56Z"),
        ];

        for (input, expected) in cases {
            let parsed = parse_date_range_with(input, DateContext::with_now(now))
                .unwrap_or_else(|error| panic!("{input}: {error}"));
            assert_eq!(format_datetime(parsed.start), expected, "input: {input}");
        }
    }

    /// Day names cover the whole day, the same way `2026-06-04` does, so they
    /// work as filter bounds rather than landing on one instant inside the day.
    #[test]
    fn relative_day_names_cover_the_whole_day() {
        let now = parse_date_range("2026-06-04T12:34:56Z").unwrap().start;

        let yesterday = parse_date_range_with("yesterday", DateContext::with_now(now)).unwrap();
        assert_eq!(format_datetime(yesterday.start), "2026-06-03T00:00:00Z");
        assert_eq!(format_datetime(yesterday.end), "2026-06-03T23:59:59Z");

        let today = parse_date_range_with("today", DateContext::with_now(now)).unwrap();
        assert_eq!(format_datetime(today.start), "2026-06-04T00:00:00Z");
        assert_eq!(format_datetime(today.end), "2026-06-04T23:59:59Z");
    }

    #[test]
    fn relative_text_that_names_no_span_is_still_rejected() {
        let now = parse_date_range("2026-06-04T12:34:56Z").unwrap().start;

        for input in [
            "ago",
            "in the past",
            "some time ago",
            "last banana",
            "3 fortnights ago",
        ] {
            assert!(
                parse_date_range_with(input, DateContext::with_now(now)).is_err(),
                "should not have parsed: {input}"
            );
        }
    }

    /// `IST` is +05:30 in India, +01:00 in Ireland, and +03:00 in Israel during
    /// daylight time. Without a country code the India reading applies, because
    /// that is the one feeds use most.
    #[test]
    fn ambiguous_timezone_names_follow_the_publishing_country() {
        let cases = [
            ("https://example.in/feed.xml", "2026-06-04T07:04:56Z"),
            ("https://example.ie/feed.xml", "2026-06-04T11:34:56Z"),
            ("https://example.il/feed.xml", "2026-06-04T09:34:56Z"),
            ("https://example.com/feed.xml", "2026-06-04T07:04:56Z"),
        ];

        for (source_url, expected) in cases {
            let feed = parse_feed_document(
                &rss_with_pub_date("Thu, 04 Jun 2026 12:34:56 IST"),
                source_url,
            )
            .unwrap();

            assert_eq!(
                feed.items[0].release_date.as_deref(),
                Some(expected),
                "source: {source_url}"
            );
        }
    }

    /// RSS has no update element, so feeds borrow `atom:updated`. feed-rs drops
    /// it, so the borrowed date has to be read back off the document.
    #[test]
    fn rss_items_keep_a_borrowed_atom_update_date() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom">
              <channel>
                <title>Updated</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>Revised</title>
                  <guid>revised-1</guid>
                  <pubDate>Thu, 04 Jun 2026 12:34:56 GMT</pubDate>
                  <atom:updated>2026-06-05T08:00:00Z</atom:updated>
                </item>
              </channel>
            </rss>"#,
            "https://example.com/feed.xml",
        )
        .unwrap();

        let item = &feed.items[0];
        assert_eq!(item.published.as_deref(), Some("2026-06-04T12:34:56Z"));
        assert_eq!(item.updated.as_deref(), Some("2026-06-05T08:00:00Z"));
        assert_eq!(
            item.release_date.as_deref(),
            Some("2026-06-04T12:34:56Z"),
            "publication date still wins for the release date"
        );
    }

    /// An item carrying only a borrowed update date should still be dated.
    #[test]
    fn rss_items_fall_back_to_a_borrowed_update_date() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0" xmlns:dcterms="http://purl.org/dc/terms/">
              <channel>
                <title>Updated</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>Only Modified</title>
                  <guid>modified-1</guid>
                  <dcterms:modified>2026-06-05T08:00:00Z</dcterms:modified>
                </item>
              </channel>
            </rss>"#,
            "https://example.com/feed.xml",
        )
        .unwrap();

        assert_eq!(
            feed.items[0].release_date.as_deref(),
            Some("2026-06-05T08:00:00Z")
        );
        assert_eq!(feed.items[0].date_source.as_deref(), Some("updated"));
    }

    /// The scan that recovers those dates pairs items with document order, so it
    /// has to leave items alone when the block does not name them.
    #[test]
    fn borrowed_update_dates_are_ignored_when_the_item_does_not_match() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom">
              <channel>
                <title>Mismatch</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>Anonymous</title>
                  <pubDate>Thu, 04 Jun 2026 12:34:56 GMT</pubDate>
                  <atom:updated>2026-06-05T08:00:00Z</atom:updated>
                </item>
              </channel>
            </rss>"#,
            "",
        )
        .unwrap();

        assert_eq!(
            feed.items[0].updated, None,
            "an item with no id or link cannot be matched to a block"
        );
        assert_eq!(
            feed.items[0].release_date.as_deref(),
            Some("2026-06-04T12:34:56Z"),
            "the publication date is still read straight off the item"
        );
    }

    /// RSS 2.0 has no update element, so feed-rs fills `updated` from `pubDate`.
    /// Reporting that copy would make a never-revised item look revised and let
    /// `date_field: "updated"` filter on the publication date without saying so.
    #[test]
    fn rss_items_without_an_update_element_report_no_update_date() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>Plain</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>Never Revised</title>
                  <guid>plain-1</guid>
                  <pubDate>Thu, 04 Jun 2026 12:34:56 GMT</pubDate>
                </item>
              </channel>
            </rss>"#,
            "https://example.com/feed.xml",
        )
        .unwrap();

        let item = &feed.items[0];
        assert_eq!(item.published.as_deref(), Some("2026-06-04T12:34:56Z"));
        assert_eq!(item.updated, None);
        assert_eq!(item.release_date.as_deref(), Some("2026-06-04T12:34:56Z"));
        assert_eq!(item.date_source.as_deref(), Some("published"));
        assert!(
            feed.warnings.is_empty(),
            "a dated item is not undated: {:?}",
            feed.warnings
        );
    }

    /// `dcterms:lastModified` is how Welt and other German outlets spell the
    /// update time that RSS 2.0 has no element for.
    #[test]
    fn rss_items_keep_a_borrowed_dcterms_last_modified_date() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0" xmlns:dcterms="http://purl.org/dc/terms/">
              <channel>
                <title>Updated</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>Revised</title>
                  <guid isPermaLink="false">revised-1</guid>
                  <pubDate>Thu, 04 Jun 2026 12:34:56 GMT</pubDate>
                  <dcterms:lastModified>2026-06-05T08:00:00.748Z</dcterms:lastModified>
                </item>
              </channel>
            </rss>"#,
            "https://www.welt.de/feeds/topnews.rss",
        )
        .unwrap();

        let item = &feed.items[0];
        assert_eq!(item.published.as_deref(), Some("2026-06-04T12:34:56Z"));
        assert_eq!(item.updated.as_deref(), Some("2026-06-05T08:00:00Z"));
        assert_eq!(
            item.release_date.as_deref(),
            Some("2026-06-04T12:34:56Z"),
            "publication date still wins for the release date"
        );
    }

    /// An Atom feed whose only `<link>` is `rel="self"` describes where the feed
    /// lives, not where the publication does. `source_url` already records that.
    #[test]
    fn a_self_link_is_not_reported_as_the_feed_link() {
        let feed = parse_feed_document(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <feed xmlns="http://www.w3.org/2005/Atom">
              <title>Self Only</title>
              <id>urn:example:self-only</id>
              <link rel="self" href="https://example.com/feed.atom"/>
              <entry>
                <title>Entry</title>
                <id>urn:example:entry-1</id>
                <updated>2026-06-04T12:34:56Z</updated>
                <link rel="enclosure" href="https://example.com/audio.mp3"/>
              </entry>
            </feed>"#,
            "https://example.com/feed.atom",
        )
        .unwrap();

        assert_eq!(feed.feed.link, None);
        assert_eq!(
            feed.feed.source_url.as_deref(),
            Some("https://example.com/feed.atom")
        );
        assert_eq!(
            feed.items[0].link, None,
            "an enclosure is not the item's own page"
        );
    }

    #[test]
    fn date_range_expands_day_month_and_year_inputs() {
        let day = parse_date_range("2026-06-04").unwrap();
        assert_eq!(format_datetime(day.start), "2026-06-04T00:00:00Z");
        assert_eq!(format_datetime(day.end), "2026-06-04T23:59:59Z");

        let month = parse_date_range("2026-06").unwrap();
        assert_eq!(format_datetime(month.start), "2026-06-01T00:00:00Z");
        assert_eq!(format_datetime(month.end), "2026-06-30T23:59:59Z");

        let year = parse_date_range("2026").unwrap();
        assert_eq!(format_datetime(year.start), "2026-01-01T00:00:00Z");
        assert_eq!(format_datetime(year.end), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn date_input_coercion_accepts_flow_like_date_objects() {
        let wrapped = json!({
            "Date": {
                "iso": "2026-06-04T12:34:56Z"
            }
        });
        let direct = json!("2026-06-04");

        assert_eq!(
            input_date_value_to_string(Some(&wrapped)),
            "2026-06-04T12:34:56Z"
        );
        assert_eq!(input_date_value_to_string(Some(&direct)), "2026-06-04");
        assert_eq!(input_date_value_to_string(None), "");
    }

    #[test]
    fn item_filter_pipeline_can_search_category_date_dedupe_and_limit() {
        let items = vec![
            test_item("1", "Rust RSS", "https://example.com/1", "2026-06-01"),
            test_item(
                "2",
                "Rust Atom",
                "https://example.com/2",
                "2026-06-04T23:59:59Z",
            ),
            test_item(
                "3",
                "Rust Future",
                "https://example.com/3",
                "2026-06-05T00:00:00Z",
            ),
            test_item(
                "4",
                "Other",
                "https://example.com/4",
                "2026-06-04T10:00:00Z",
            ),
            test_item(
                "2-duplicate",
                "Rust Atom",
                "https://example.com/2",
                "2026-06-04T23:59:59Z",
            ),
        ];

        let searched = search_feed_items(items, "rust");
        let categorized = filter_feed_items_by_category(searched, "engineering");
        let dated = filter_feed_items_by_date(
            categorized,
            FeedItemDateFilter {
                released_from: "2026-06-01",
                released_to: "2026-06-04",
                date_field: "release_date",
                include_undated: false,
            },
        )
        .unwrap();
        let deduped = dedupe_feed_items(dated);
        let limited = limit_feed_items(deduped, 2);

        assert_eq!(limited.len(), 2);
        assert_eq!(limited[0].id.as_deref(), Some("1"));
        assert_eq!(limited[1].id.as_deref(), Some("2"));
    }

    #[test]
    fn filter_feed_items_by_date_can_include_undated_items() {
        let mut undated = test_item("2", "Undated", "https://example.com/2", "");
        undated.release_date = None;
        undated.release_timestamp = None;
        undated.published = None;

        let filtered = filter_feed_items_by_date(
            vec![
                test_item("1", "Dated", "https://example.com/1", "2026-06-01"),
                undated,
            ],
            FeedItemDateFilter {
                released_from: "2026-06",
                released_to: "",
                date_field: "release_date",
                include_undated: true,
            },
        )
        .unwrap();

        assert_eq!(filtered.len(), 2);
    }

    /// A scheduled workflow wants "since the last run" more often than a literal
    /// date, so the bounds accept the same relative text feed dates can use.
    #[test]
    fn filter_feed_items_by_date_accepts_relative_bounds() {
        let recent = format_datetime(Utc::now() - chrono::Duration::hours(2));
        let stale = format_datetime(Utc::now() - chrono::Duration::days(30));

        let filtered = filter_feed_items_by_date(
            vec![
                test_item("1", "Recent", "https://example.com/1", &recent),
                test_item("2", "Stale", "https://example.com/2", &stale),
            ],
            FeedItemDateFilter {
                released_from: "7 days ago",
                released_to: "",
                date_field: "release_date",
                include_undated: false,
            },
        )
        .unwrap();

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].title, "Recent");
    }

    #[test]
    fn filter_feed_items_by_date_rejects_invalid_date_bound() {
        let error = filter_feed_items_by_date(
            vec![test_item(
                "1",
                "Dated",
                "https://example.com/1",
                "2026-06-01",
            )],
            FeedItemDateFilter {
                released_from: "not a date",
                released_to: "",
                date_field: "release_date",
                include_undated: false,
            },
        )
        .unwrap_err();

        assert!(error.contains("Could not parse release date"));
    }

    #[test]
    fn split_item_nodes_have_small_editor_surfaces() {
        let search = SearchFeedItemsNode.get_node();
        assert_eq!(search.name, "search_feed_items");
        assert_eq!(search.category, "RSS/Items");
        assert_eq!(search.pins.len(), 4);

        let category = FilterFeedItemsByCategoryNode.get_node();
        assert_eq!(category.name, "filter_feed_items_by_category");
        assert_eq!(category.pins.len(), 4);

        let dedupe = DedupeFeedItemsNode.get_node();
        assert_eq!(dedupe.name, "dedupe_feed_items");
        assert_eq!(dedupe.pins.len(), 3);

        let limit = LimitFeedItemsNode.get_node();
        assert_eq!(limit.name, "limit_feed_items");
        assert_eq!(limit.pins.len(), 4);
    }

    #[test]
    fn filter_feed_items_by_date_node_definition() {
        let node = FilterFeedItemsByDateNode.get_node();
        assert_eq!(node.name, "filter_feed_items_by_date");
        assert_eq!(node.category, "RSS/Items");

        let items_pin = node.pins.iter().find(|pin| pin.name == "items").unwrap();
        assert_eq!(items_pin.data_type, VariableType::Struct);
        assert_eq!(items_pin.value_type, Some(ValueType::Array));
        assert_eq!(items_pin.enforce_schema, Some(true));

        let released_from_pin = node
            .pins
            .iter()
            .find(|pin| pin.name == "released_from")
            .unwrap();
        assert_eq!(released_from_pin.data_type, VariableType::Date);

        let released_to_pin = node
            .pins
            .iter()
            .find(|pin| pin.name == "released_to")
            .unwrap();
        assert_eq!(released_to_pin.data_type, VariableType::Date);

        let output_pin = node
            .pins
            .iter()
            .find(|pin| pin.name == "filtered_items")
            .unwrap();
        assert_eq!(output_pin.data_type, VariableType::Struct);
        assert_eq!(output_pin.value_type, Some(ValueType::Array));
        assert_eq!(output_pin.enforce_schema, Some(true));
    }

    #[test]
    fn feed_item_to_markdown_formats_metadata_and_summary() {
        let mut item = test_item(
            "1",
            "Rust RSS",
            "https://example.com/1",
            "2026-06-01T10:00:00Z",
        );
        item.summary = Some("A useful summary.".to_string());
        item.author = Some("Ada".to_string());

        let markdown = feed_item_to_markdown(&item, true, true, false);
        assert!(markdown.contains("## Rust RSS"));
        assert!(markdown.contains("[Open original](https://example.com/1)"));
        assert!(markdown.contains("Released: 2026-06-01T10:00:00Z"));
        assert!(markdown.contains("Author: Ada"));
        assert!(markdown.contains("A useful summary."));
    }

    #[test]
    fn feed_item_to_markdown_node_definition() {
        let node = FeedItemToMarkdownNode.get_node();
        assert_eq!(node.name, "feed_item_to_markdown");
        assert_eq!(node.category, "RSS/Formatting");

        let item_pin = node.pins.iter().find(|pin| pin.name == "item").unwrap();
        assert_eq!(item_pin.data_type, VariableType::Struct);
        assert_eq!(item_pin.enforce_schema, Some(true));
    }

    #[test]
    fn feed_item_schema_has_expected_fields() {
        let node = FilterFeedItemsByDateNode.get_node();
        let items_pin = node.pins.iter().find(|pin| pin.name == "items").unwrap();
        let schema_str = items_pin.schema.as_ref().unwrap();
        let schema: serde_json::Value = serde_json::from_str(schema_str).unwrap();
        let props = schema.get("properties").unwrap();

        assert!(props.get("title").is_some());
        assert!(props.get("link").is_some());
        assert!(props.get("categories").is_some());
        assert!(props.get("release_date").is_some());
        assert!(props.get("release_timestamp").is_some());
    }

    fn rss_with_pub_date(published: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <rss version="2.0">
              <channel>
                <title>Regional</title>
                <link>https://example.com</link>
                <description>Updates</description>
                <item>
                  <title>Regional Item</title>
                  <guid>regional-1</guid>
                  <pubDate>{published}</pubDate>
                </item>
              </channel>
            </rss>"#
        )
    }

    fn test_item(id: &str, title: &str, link: &str, published: &str) -> FeedItem {
        let release_range = parse_date_range(published).ok();
        FeedItem {
            id: Some(id.to_string()),
            title: title.to_string(),
            link: Some(link.to_string()),
            author: None,
            published: optional_trimmed(published),
            updated: None,
            release_date: release_range
                .as_ref()
                .map(|range| format_datetime(range.start)),
            release_timestamp: release_range.map(|range| range.start.timestamp()),
            date_source: Some("published".to_string()),
            summary: None,
            content: None,
            categories: vec!["engineering".to_string()],
        }
    }

    fn optional_trimmed(value: &str) -> Option<String> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
}

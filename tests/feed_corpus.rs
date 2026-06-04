use std::collections::{HashMap, HashSet};

use flow_like_wasm_sdk::{inventory, Context, ExecutionInput, ExecutionResult, WasmNodeEntry};
use node_package_rss_utils as _;
use serde_json::{json, Map, Value};

const CORPUS: &str = include_str!("feed_corpus.csv");

#[test]
fn feed_corpus_has_200_unique_public_feed_targets() {
    let rows = corpus_rows();
    assert_eq!(rows.len(), 200, "feed corpus should contain 200 feeds");

    let mut seen = HashSet::new();
    for (category, url) in rows {
        assert!(!category.trim().is_empty(), "category is required");
        assert!(
            url.starts_with("https://") || url.starts_with("http://"),
            "feed URL must be absolute: {url}"
        );
        assert!(!url.contains(' '), "feed URL contains spaces: {url}");
        assert!(seen.insert(url), "duplicate feed URL: {url}");
    }
}

#[test]
fn feed_corpus_covers_requested_validation_sources() {
    let mut counts = HashMap::new();
    for (category, _) in corpus_rows() {
        *counts.entry(category).or_insert(0usize) += 1;
    }

    assert_eq!(counts.get("reddit"), Some(&50));
    assert_eq!(counts.get("aws"), Some(&25));
    assert_eq!(counts.get("news"), Some(&50));
    assert_eq!(counts.get("tech"), Some(&50));
    assert_eq!(counts.get("github"), Some(&25));
}

#[test]
fn feed_corpus_smoke_tests_every_node_offline() {
    let rows = corpus_rows();
    let nodes = node_registry();

    for (index, (category, url)) in rows.iter().copied().enumerate() {
        let normalized = run_node(
            &nodes,
            "normalize_feed_url",
            json!({
                "url": url,
                "assume_https": true,
                "strip_fragment": true
            }),
        );
        let normalized_url = output_string(&normalized, "normalized_url");
        assert!(
            normalized_url.starts_with("http://") || normalized_url.starts_with("https://"),
            "Normalize Feed URL returned a non-absolute URL for {url}: {normalized_url}"
        );
        assert!(
            !normalized_url.contains('#'),
            "Normalize Feed URL should strip fragments: {normalized_url}"
        );

        let request = run_node(
            &nodes,
            "build_feed_request",
            json!({
                "url": url,
                "user_agent": "RSSCorpusTest/1.0",
                "etag": "\"test-etag\"",
                "last_modified": "Thu, 04 Jun 2026 12:34:56 GMT",
                "timeout_seconds": 45
            }),
        );
        let request = output_object(&request, "request");
        assert_eq!(request.get("method").and_then(Value::as_str), Some("GET"));
        assert_eq!(request.get("url").and_then(Value::as_str), Some(url));
        assert_eq!(
            request.get("timeout_seconds").and_then(Value::as_u64),
            Some(45)
        );
        assert_header(&request, "Accept");
        assert_header(&request, "User-Agent");
        assert_header(&request, "If-None-Match");
        assert_header(&request, "If-Modified-Since");

        let html = format!(
            r#"<html><head><link rel="alternate" type="application/rss+xml" href="{}"></head></html>"#,
            html_escape(url)
        );
        let discovered = run_node(
            &nodes,
            "extract_feed_links",
            json!({
                "html": html,
                "base_url": "https://example.com/"
            }),
        );
        let feed_urls = output_array(&discovered, "feed_urls");
        assert!(
            feed_urls.iter().any(|value| value.as_str() == Some(url)),
            "Extract Feed Links did not find corpus URL: {url}"
        );

        let feed_body = rss_fixture(category, url, index);
        let parsed = run_node(
            &nodes,
            "parse_feed",
            json!({
                "feed_body": feed_body,
                "source_url": url
            }),
        );
        let parsed_items = output_array(&parsed, "items");
        assert_eq!(parsed_items.len(), 1, "Parse Feed item count for {url}");
        let item = parsed_items[0].clone();

        let searched = run_node(
            &nodes,
            "search_feed_items",
            json!({
                "items": parsed_items,
                "query": category
            }),
        );
        let searched_items = output_array(&searched, "matched_items");
        assert_eq!(searched_items.len(), 1, "Search Feed Items for {url}");

        let categorized = run_node(
            &nodes,
            "filter_feed_items_by_category",
            json!({
                "items": searched_items,
                "category": category
            }),
        );
        let categorized_items = output_array(&categorized, "filtered_items");
        assert_eq!(
            categorized_items.len(),
            1,
            "Filter Feed Items by Category for {url}"
        );

        let dated = run_node(
            &nodes,
            "filter_feed_items_by_date",
            json!({
                "items": categorized_items,
                "released_from": "2026-06-04",
                "released_to": "2026-06-04",
                "date_field": "release_date",
                "include_undated": false
            }),
        );
        let dated_items = output_array(&dated, "filtered_items");
        assert_eq!(dated_items.len(), 1, "Filter Feed Items by Date for {url}");

        let duplicated_items = json!([item.clone(), item.clone()]);
        let deduped = run_node(
            &nodes,
            "dedupe_feed_items",
            json!({
                "items": duplicated_items
            }),
        );
        let deduped_items = output_array(&deduped, "deduped_items");
        assert_eq!(deduped_items.len(), 1, "Dedupe Feed Items for {url}");

        let limited = run_node(
            &nodes,
            "limit_feed_items",
            json!({
                "items": json!([item.clone(), item.clone()]),
                "limit": 1
            }),
        );
        let limited_items = output_array(&limited, "limited_items");
        assert_eq!(limited_items.len(), 1, "Limit Feed Items for {url}");

        let markdown = run_node(
            &nodes,
            "feed_item_to_markdown",
            json!({
                "item": item,
                "include_link": true,
                "include_summary": true,
                "include_content": false
            }),
        );
        let markdown = output_string(&markdown, "markdown");
        assert!(
            markdown.contains(category),
            "Feed Item to Markdown should include category-backed title for {url}"
        );
        assert!(
            markdown.contains(url),
            "Feed Item to Markdown should include original URL for {url}"
        );
    }
}

#[test]
#[ignore = "requires network and live third-party feeds; run explicitly with --ignored"]
fn live_feed_corpus_fetches_and_parses_all_feeds() {
    let nodes = node_registry();
    let mut failures = Vec::new();

    for (_, url) in corpus_rows() {
        let output = std::process::Command::new("curl")
            .args([
                "--location",
                "--silent",
                "--show-error",
                "--fail",
                "--max-time",
                "20",
                url,
            ])
            .output();

        let output = match output {
            Ok(output) if output.status.success() => output,
            Ok(output) => {
                failures.push(format!(
                    "{url}: curl exited with {}: {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr)
                ));
                continue;
            }
            Err(error) => {
                failures.push(format!("{url}: curl failed to start: {error}"));
                continue;
            }
        };

        let feed_body = String::from_utf8_lossy(&output.stdout);
        let parsed = run_node(
            &nodes,
            "parse_feed",
            json!({
                "feed_body": feed_body,
                "source_url": url
            }),
        );

        if parsed.error.is_some() {
            failures.push(format!("{url}: {:?}", parsed.error));
        }
    }

    assert!(
        failures.is_empty(),
        "live corpus failures:\n{}",
        failures.join("\n")
    );
}

fn corpus_rows() -> Vec<(&'static str, &'static str)> {
    CORPUS
        .lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (category, url) = line
                .split_once(',')
                .unwrap_or_else(|| panic!("invalid corpus row: {line}"));
            (category.trim(), url.trim())
        })
        .collect()
}

fn node_registry() -> HashMap<String, &'static WasmNodeEntry> {
    let nodes: HashMap<_, _> = inventory::iter::<WasmNodeEntry>
        .into_iter()
        .map(|entry| ((entry.get_node)().name, entry))
        .collect();

    for expected in [
        "normalize_feed_url",
        "build_feed_request",
        "parse_feed",
        "extract_feed_links",
        "search_feed_items",
        "filter_feed_items_by_category",
        "filter_feed_items_by_date",
        "dedupe_feed_items",
        "limit_feed_items",
        "feed_item_to_markdown",
    ] {
        assert!(nodes.contains_key(expected), "missing node: {expected}");
    }

    nodes
}

fn run_node(
    nodes: &HashMap<String, &'static WasmNodeEntry>,
    name: &str,
    inputs: Value,
) -> ExecutionResult {
    let entry = nodes
        .get(name)
        .unwrap_or_else(|| panic!("node not registered: {name}"));
    let inputs = inputs
        .as_object()
        .unwrap_or_else(|| panic!("inputs must be an object for {name}"))
        .clone();

    let result = (entry.run)(Context::from_input(ExecutionInput {
        inputs,
        node_id: format!("test-{name}"),
        run_id: "feed-corpus".to_string(),
        app_id: "rss-utils-tests".to_string(),
        board_id: "feed-corpus".to_string(),
        user_id: "test-user".to_string(),
        stream_state: false,
        log_level: 0,
        node_name: name.to_string(),
    }));

    assert!(
        result.error.is_none(),
        "{name} failed with {:?}",
        result.error
    );
    assert!(
        result.activate_exec.is_empty(),
        "{name} unexpectedly activated execution pins: {:?}",
        result.activate_exec
    );
    result
}

fn output_string(result: &ExecutionResult, name: &str) -> String {
    result
        .outputs
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing string output: {name}"))
        .to_string()
}

fn output_array(result: &ExecutionResult, name: &str) -> Vec<Value> {
    result
        .outputs
        .get(name)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("missing array output: {name}"))
        .clone()
}

fn output_object(result: &ExecutionResult, name: &str) -> Map<String, Value> {
    result
        .outputs
        .get(name)
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("missing object output: {name}"))
        .clone()
}

fn assert_header(request: &Map<String, Value>, name: &str) {
    let headers = request
        .get("headers")
        .and_then(Value::as_array)
        .expect("request headers must be an array");
    assert!(
        headers.iter().any(|header| {
            header
                .get("name")
                .and_then(Value::as_str)
                .map(|candidate| candidate.eq_ignore_ascii_case(name))
                .unwrap_or(false)
        }),
        "missing request header: {name}"
    );
}

fn rss_fixture(category: &str, url: &str, index: usize) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>{category} corpus feed</title>
    <link>{url}</link>
    <description>Offline corpus fixture</description>
    <item>
      <title>{category} corpus item {index}</title>
      <link>{url}</link>
      <guid>{url}</guid>
      <pubDate>Thu, 04 Jun 2026 12:34:56 GMT</pubDate>
      <category>{category}</category>
      <description>Offline corpus item for {category}</description>
    </item>
  </channel>
</rss>"#,
        category = xml_escape(category),
        url = xml_escape(url),
        index = index
    )
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn html_escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;")
}

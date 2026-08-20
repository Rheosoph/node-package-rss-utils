//! Locks in how feed dates are read.
//!
//! Feed publishers spell dates in ways no specification sanctions, and every
//! spelling the parser stops understanding turns into items with no release
//! date - which silently drop out of every date filter rather than failing
//! loudly. The corpus pins both directions: what must be read, and what must be
//! refused.

use std::collections::HashMap;

use flow_like_wasm_sdk::{inventory, Context, ExecutionInput, ExecutionResult, WasmNodeEntry};
use node_package_rss_utils as _;
use serde_json::{json, Value};

const CORPUS: &str = include_str!("date_corpus.txt");

#[test]
fn date_corpus_reads_every_recorded_spelling() {
    let nodes = node_registry();
    let mut failures = Vec::new();

    for (input, expected) in corpus_rows() {
        let actual = release_date_for(&nodes, input);
        let expected = (!expected.is_empty()).then_some(expected);

        if actual.as_deref() != expected {
            failures.push(format!(
                "  {input:?}\n    expected {expected:?}\n    actual   {actual:?}"
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "{} of {} corpus rows read differently than recorded:\n{}",
        failures.len(),
        corpus_rows().count(),
        failures.join("\n")
    );
}

#[test]
fn date_corpus_covers_the_parser_rules() {
    let rows: Vec<_> = corpus_rows().collect();
    assert!(
        rows.len() >= 100,
        "corpus should stay broad, got {}",
        rows.len()
    );
    assert!(
        rows.iter()
            .filter(|(_, expected)| expected.is_empty())
            .count()
            >= 10,
        "corpus needs inputs that must be refused, not only ones that parse"
    );
}

/// Mangled dates must be refused or read, never crash the node.
///
/// The component is built with `panic = "abort"`, so a panic anywhere in the
/// date path takes down the whole workflow rather than skipping one item. Every
/// corpus row is chopped, padded, and byte-swapped to push the parser through
/// its slicing and indexing paths.
#[test]
fn mangled_dates_never_panic() {
    let nodes = node_registry();

    for (input, _) in corpus_rows() {
        for mutation in mutations(input) {
            let result = std::panic::catch_unwind(|| release_date_for(&nodes, &mutation));
            assert!(result.is_ok(), "panicked on {mutation:?} (from {input:?})");
        }
    }
}

/// Truncations at every boundary, padding, and character substitutions.
fn mutations(input: &str) -> Vec<String> {
    let mut mutations = Vec::new();

    for (index, _) in input.char_indices() {
        mutations.push(input[..index].to_string());
        mutations.push(input[index..].to_string());
    }

    for filler in [
        "", " ", "\t", "\u{feff}", "\u{00a0}", "0", "-", ":", "(", "/", "é", "日",
    ] {
        mutations.push(format!("{filler}{input}"));
        mutations.push(format!("{input}{filler}"));
        mutations.push(input.replace(' ', filler));
        mutations.push(input.replace(':', filler));
        mutations.push(input.replace('-', filler));
    }

    mutations.push(input.repeat(3));
    mutations.push(input.to_uppercase());
    mutations.push(input.to_lowercase());
    mutations.push(input.chars().rev().collect());
    mutations
}

fn corpus_rows() -> impl Iterator<Item = (&'static str, &'static str)> {
    CORPUS
        .lines()
        .filter(|line| !line.trim_start().starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            line.split_once('|')
                .unwrap_or_else(|| panic!("corpus row needs an expected value: {line}"))
        })
}

/// Read one date through the package's own `parse_feed` node, so the corpus
/// covers the path a workflow actually takes rather than an internal helper.
fn release_date_for(
    nodes: &HashMap<String, &'static WasmNodeEntry>,
    published: &str,
) -> Option<String> {
    let feed_body = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Date corpus</title>
    <link>https://example.com</link>
    <description>Date corpus</description>
    <item>
      <title>Corpus item</title>
      <guid>corpus-1</guid>
      <pubDate>{}</pubDate>
    </item>
  </channel>
</rss>"#,
        published.replace('&', "&amp;").replace('<', "&lt;")
    );

    let entry = nodes.get("parse_feed").expect("parse_feed node");
    let result: ExecutionResult = (entry.run)(Context::from_input(ExecutionInput {
        inputs: json!({ "feed_body": feed_body, "source_url": "https://example.com/feed.xml" })
            .as_object()
            .expect("inputs object")
            .clone(),
        node_id: "date-corpus".to_string(),
        run_id: "date-corpus".to_string(),
        app_id: "rss-utils-tests".to_string(),
        board_id: "date-corpus".to_string(),
        user_id: "test-user".to_string(),
        stream_state: false,
        log_level: 0,
        node_name: "parse_feed".to_string(),
    }));

    result
        .outputs
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("release_date"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn node_registry() -> HashMap<String, &'static WasmNodeEntry> {
    inventory::iter::<WasmNodeEntry>
        .into_iter()
        .map(|entry| ((entry.get_node)().name, entry))
        .collect()
}

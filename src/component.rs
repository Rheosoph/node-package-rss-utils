//! Component exports, in place of the SDK's `wasm_main!()`.
//!
//! The exports and node dispatch match `wasm_main!()` in flow-like-wasm-sdk
//! 0.3.7, and the result JSON is the same. Two things differ, both because the
//! whole run has to fit in the package's capped linear memory:
//!
//! - The input string is dropped as soon as it is parsed. The macro keeps it
//!   until the result has been serialized, which holds a second copy of every
//!   input, including a multi-megabyte feed body, at the run's peak.
//! - The result is written into a buffer sized to it exactly. The SDK's
//!   `to_wasm()` grows its buffer by doubling, so the last growth briefly holds
//!   the old buffer plus one up to twice the result's size.
//!
//! Together these lower Parse Feed's peak memory by a fifth to a third.
//! Fold this back into `wasm_main!()` once the SDK releases the same changes.

// Only the wasm32 exports call into this module outside of tests.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use flow_like_wasm_sdk::{inventory, Context, ExecutionResult, NodeDefinition, WasmNodeEntry};
use serde::Serialize;

pub(crate) fn get_node_json() -> String {
    inventory::iter::<WasmNodeEntry>
        .into_iter()
        .next()
        .map(|entry| serde_json::to_string(&(entry.get_node)()).unwrap_or_default())
        .unwrap_or_else(|| "{}".to_string())
}

pub(crate) fn get_nodes_json() -> String {
    let nodes: Vec<NodeDefinition> = inventory::iter::<WasmNodeEntry>
        .into_iter()
        .map(|entry| (entry.get_node)())
        .collect();
    serde_json::to_string(&nodes).unwrap_or_default()
}

pub(crate) fn run_json(input: String) -> String {
    let ctx = match Context::from_bytes(input.as_bytes()) {
        Ok(ctx) => ctx,
        Err(error) => return to_exact_json(&ExecutionResult::error(error)),
    };
    drop(input);

    let node_name = ctx.node_name().to_string();
    let entry = inventory::iter::<WasmNodeEntry>
        .into_iter()
        .find(|entry| (entry.get_node)().name == node_name);
    let result = match entry {
        Some(entry) => (entry.run)(ctx),
        None => ExecutionResult::error(format!("Unknown node: {node_name}")),
    };
    to_exact_json(&result)
}

/// Serializes in two passes, counting the bytes first, so the returned string
/// is allocated once at its final size. Errors yield an empty string, as the
/// SDK's `to_wasm()` does.
fn to_exact_json<T: Serialize>(value: &T) -> String {
    struct ByteCounter(usize);

    impl std::io::Write for ByteCounter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut counter = ByteCounter(0);
    if serde_json::to_writer(&mut counter, value).is_err() {
        return String::new();
    }
    let mut buffer = Vec::with_capacity(counter.0);
    if serde_json::to_writer(&mut buffer, value).is_err() {
        return String::new();
    }
    String::from_utf8(buffer).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
struct Component;

#[cfg(target_arch = "wasm32")]
impl flow_like_wasm_sdk::Guest for Component {
    fn get_node() -> String {
        get_node_json()
    }

    fn get_nodes() -> String {
        get_nodes_json()
    }

    fn run(input: String) -> String {
        run_json(input)
    }

    fn get_abi_version() -> u32 {
        flow_like_wasm_sdk::ABI_VERSION
    }
}

#[cfg(target_arch = "wasm32")]
flow_like_wasm_sdk::export!(Component);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// The result the SDK's `wasm_main!()` would return for the same input.
    fn sdk_run_json(input: &str) -> String {
        let ctx = match Context::from_bytes(input.as_bytes()) {
            Ok(ctx) => ctx,
            Err(error) => return ExecutionResult::error(error).to_wasm(),
        };
        let node_name = ctx.node_name().to_string();
        for entry in inventory::iter::<WasmNodeEntry> {
            if (entry.get_node)().name == node_name {
                return (entry.run)(ctx).to_wasm();
            }
        }
        ExecutionResult::error(format!("Unknown node: {node_name}")).to_wasm()
    }

    fn execution_input(node_name: &str, inputs: Value) -> String {
        json!({
            "inputs": inputs,
            "node_id": "node",
            "run_id": "run",
            "app_id": "app",
            "board_id": "board",
            "user_id": "user",
            "stream_state": false,
            "log_level": 4,
            "node_name": node_name
        })
        .to_string()
    }

    fn assert_same_result(input: &str) {
        let ours = run_json(input.to_string());
        let sdk = sdk_run_json(input);
        let ours_value: Value = serde_json::from_str(&ours).expect("result is JSON");
        let sdk_value: Value = serde_json::from_str(&sdk).expect("SDK result is JSON");
        // Top-level outputs come out of a HashMap, so only their order may differ.
        assert_eq!(ours_value, sdk_value);
        assert_eq!(ours.len(), sdk.len());
        // Below the top level the key order is fixed, so it has to match exactly.
        if let (Some(ours_feed), Some(sdk_feed)) = (
            ours_value.pointer("/outputs/parsed_feed"),
            sdk_value.pointer("/outputs/parsed_feed"),
        ) {
            assert_eq!(ours_feed.to_string(), sdk_feed.to_string());
        }
    }

    #[test]
    fn run_matches_the_sdk_result_for_a_parsed_feed() {
        let feed = r#"<?xml version="1.0"?>
            <rss version="2.0"><channel><title>Example</title><link>https://example.com/</link>
            <item><title>Dated "quoted" item</title><link>https://example.com/a</link>
                <pubDate>Thu, 20 Aug 2026 10:00:00 +0200</pubDate><category>news</category>
                <description><![CDATA[<p>Body with "quotes" and ünïcode</p>]]></description></item>
            <item><title>Undated item</title><link>https://example.com/b</link>
                <pubDate>sometime soon</pubDate></item>
            </channel></rss>"#;
        let input = execution_input(
            "parse_feed",
            json!({ "feed_body": feed, "source_url": "https://example.com/feed.xml" }),
        );
        assert_same_result(&input);

        // Parse Feed assembles its two item outputs from one tree; both must still
        // be exactly what serializing the parsed feed directly produces.
        let expected = serde_json::to_value(
            crate::parser::parse_feed_document(feed, "https://example.com/feed.xml").unwrap(),
        )
        .unwrap();
        let result: Value = serde_json::from_str(&run_json(input)).unwrap();
        assert_eq!(
            result["outputs"]["parsed_feed"].to_string(),
            expected.to_string()
        );
        assert_eq!(
            result["outputs"]["items"].to_string(),
            expected["items"].to_string()
        );
        assert_eq!(result["outputs"]["items"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn run_matches_the_sdk_result_for_a_failed_parse() {
        assert_same_result(&execution_input(
            "parse_feed",
            json!({ "feed_body": "not a feed", "source_url": "" }),
        ));
    }

    #[test]
    fn run_matches_the_sdk_result_for_an_unknown_node() {
        assert_same_result(&execution_input("no_such_node", json!({})));
    }

    #[test]
    fn run_matches_the_sdk_result_for_unreadable_input() {
        assert_same_result("{ not json");
    }

    #[test]
    fn node_listings_match_the_sdk() {
        let nodes: Vec<NodeDefinition> = inventory::iter::<WasmNodeEntry>
            .into_iter()
            .map(|entry| (entry.get_node)())
            .collect();
        assert_eq!(get_nodes_json(), serde_json::to_string(&nodes).unwrap());
        assert_eq!(get_node_json(), serde_json::to_string(&nodes[0]).unwrap());
    }
}

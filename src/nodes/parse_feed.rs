use crate::parser::parse_feed_document;
use crate::types::{FeedItem, ParsedFeed};
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct ParseFeedNode;

impl WasmNode for ParseFeedNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "parse_feed",
            "Parse Feed",
            "Parses RSS, Atom, RDF, and JSON Feed content into normalized feed items",
            "RSS/Parsing",
        );
        node.add_input_pin(
            "feed_body",
            "Feed Body",
            "RSS, Atom, RDF, or JSON Feed document body",
            VariableType::String,
        )
        .set_default_value(json!(""));
        node.add_input_pin(
            "source_url",
            "Source URL",
            "Optional URL the feed body came from",
            VariableType::String,
        )
        .set_default_value(json!(""));
        node.add_output_pin(
            "parsed_feed",
            "Parsed Feed",
            "Normalized feed metadata, items, and parser warnings",
            VariableType::Struct,
        )
        .set_schema::<ParsedFeed>()
        .set_enforce_schema(true);
        node.add_output_pin(
            "items",
            "Items",
            "Normalized feed items",
            VariableType::Struct,
        )
        .set_schema::<FeedItem>()
        .set_value_type(ValueType::Array)
        .set_enforce_schema(true);
        node.add_output_pin(
            "item_count",
            "Item Count",
            "Number of parsed items",
            VariableType::Integer,
        );
        node.add_output_pin(
            "feed_type",
            "Feed Type",
            "Detected feed format",
            VariableType::String,
        );
        node.add_output_pin(
            "warnings",
            "Warnings",
            "Parser and normalization warnings",
            VariableType::String,
        )
        .set_value_type(ValueType::Array);
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let mut parsed_feed = match parse_input(&ctx) {
            Ok(feed) => feed,
            Err(error) => return ctx.fail(error),
        };

        ctx.set_output("item_count", parsed_feed.items.len() as i64);
        ctx.set_output("feed_type", parsed_feed.feed.feed_type.clone());
        ctx.set_output_json("warnings", &parsed_feed.warnings);

        // The item structs are freed as soon as their JSON tree exists, and
        // `parsed_feed` reuses that tree instead of serializing the structs a
        // second time, so the structs and both trees are never alive together.
        let items = std::mem::take(&mut parsed_feed.items);
        let Ok(items_value) = serde_json::to_value(&items) else {
            return ctx.finish();
        };
        drop(items);
        if let Ok(mut parsed_feed_value) = serde_json::to_value(&parsed_feed) {
            if let Some(slot) = parsed_feed_value.get_mut("items") {
                *slot = items_value.clone();
            }
            ctx.set_output("parsed_feed", parsed_feed_value);
        }
        ctx.set_output("items", items_value);
        ctx.finish()
    }
}

/// Reads the inputs and parses the feed, logging as it goes.
///
/// The feed body is borrowed from the execution input rather than copied out
/// with `get_string`, which would keep a second copy of the whole document in
/// memory for the rest of the run.
fn parse_input(ctx: &Context) -> Result<ParsedFeed, String> {
    let feed_body = ctx
        .get_input("feed_body")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let source_url = ctx.get_string("source_url").unwrap_or_default();
    let body_bytes = feed_body.len();

    ctx.info(&format!(
        "Parse Feed input: body_bytes={body_bytes}, source_url='{}'",
        log_value(&source_url)
    ));

    if source_url.trim().is_empty() {
        ctx.warn("Parse Feed source_url is empty; relative feed links cannot be resolved with request context");
    }

    if feed_body.trim().is_empty() {
        ctx.error("Parse Feed failed: feed_body is empty or whitespace only");
    } else {
        ctx.debug(&format!(
            "Parse Feed body preview: '{}'",
            log_value(first_non_empty_line(feed_body))
        ));
    }

    let parsed_feed = parse_feed_document(feed_body, &source_url).inspect_err(|error| {
        ctx.error(&format!(
            "Parse Feed failed: source_url='{}', body_bytes={body_bytes}, first_non_empty_line='{}', error='{error}'",
            log_value(&source_url),
            log_value(first_non_empty_line(feed_body))
        ));
    })?;

    if !parsed_feed.warnings.is_empty() {
        ctx.warn(&format!(
            "Parse Feed completed with {} warning(s); first='{}'",
            parsed_feed.warnings.len(),
            log_value(&parsed_feed.warnings[0])
        ));
    }
    ctx.info(&format!(
        "Parse Feed succeeded: feed_type='{}', item_count={}, warnings={}",
        parsed_feed.feed.feed_type,
        parsed_feed.items.len(),
        parsed_feed.warnings.len()
    ));

    Ok(parsed_feed)
}

fn first_non_empty_line(value: &str) -> &str {
    value
        .lines()
        .find(|line| !line.trim().is_empty())
        .map(str::trim)
        .unwrap_or("")
}

fn log_value(value: &str) -> String {
    const MAX_CHARS: usize = 240;
    let mut normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() > MAX_CHARS {
        normalized = normalized.chars().take(MAX_CHARS).collect::<String>();
        normalized.push_str("...");
    }
    normalized
}

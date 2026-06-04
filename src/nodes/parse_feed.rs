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
        let feed_body = ctx.get_string("feed_body").unwrap_or_default();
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
                log_value(first_non_empty_line(&feed_body))
            ));
        }

        let parsed_feed = match parse_feed_document(&feed_body, &source_url) {
            Ok(feed) => feed,
            Err(error) => {
                ctx.error(&format!(
                    "Parse Feed failed: source_url='{}', body_bytes={body_bytes}, first_non_empty_line='{}', error='{error}'",
                    log_value(&source_url),
                    log_value(first_non_empty_line(&feed_body))
                ));
                return ctx.fail(error);
            }
        };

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

        ctx.set_output("item_count", parsed_feed.items.len() as i64);
        ctx.set_output("feed_type", parsed_feed.feed.feed_type.clone());
        ctx.set_output_json("warnings", &parsed_feed.warnings);
        ctx.set_output_json("items", &parsed_feed.items);
        ctx.set_output_json("parsed_feed", &parsed_feed);
        ctx.finish()
    }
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

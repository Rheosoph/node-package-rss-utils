use crate::discovery::normalize_feed_url;
use crate::types::{FeedFetchRequest, FeedHttpHeader};
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct BuildFeedRequestNode;

impl WasmNode for BuildFeedRequestNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "build_feed_request",
            "Build Feed Request",
            "Builds an HTTP request descriptor for RSS and Atom feed fetches",
            "RSS/Fetch",
        );
        node.add_input_pin("url", "URL", "Feed URL to request", VariableType::String)
            .set_default_value(json!(""));
        node.add_input_pin(
            "user_agent",
            "User Agent",
            "User-Agent header sent to feed servers",
            VariableType::String,
        )
        .set_default_value(json!("FlowLikeRSSUtils/0.1"));
        node.add_input_pin(
            "etag",
            "ETag",
            "Previous ETag for conditional GET requests",
            VariableType::String,
        )
        .set_default_value(json!(""));
        node.add_input_pin(
            "last_modified",
            "Last Modified",
            "Previous Last-Modified value for conditional GET requests",
            VariableType::String,
        )
        .set_default_value(json!(""));
        node.add_input_pin(
            "timeout_seconds",
            "Timeout Seconds",
            "Request timeout in seconds",
            VariableType::Integer,
        )
        .set_default_value(json!(30));
        node.add_output_pin(
            "request",
            "Request",
            "HTTP request descriptor for a feed fetch",
            VariableType::Struct,
        )
        .set_schema::<FeedFetchRequest>()
        .set_enforce_schema(true);
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let url = normalize_feed_url(&ctx.get_string("url").unwrap_or_default(), true, true);
        let user_agent = value_or_default(ctx.get_string("user_agent"), "FlowLikeRSSUtils/0.1");
        let timeout_seconds = ctx.get_i64("timeout_seconds").unwrap_or(30).clamp(1, 300) as u32;

        let mut headers = vec![
            FeedHttpHeader {
                name: "Accept".to_string(),
                value: "application/rss+xml, application/atom+xml, application/feed+json, application/json;q=0.9, application/xml;q=0.9, text/xml;q=0.8, */*;q=0.1".to_string(),
            },
            FeedHttpHeader {
                name: "User-Agent".to_string(),
                value: user_agent,
            },
        ];

        push_optional_header(&mut headers, "If-None-Match", ctx.get_string("etag"));
        push_optional_header(
            &mut headers,
            "If-Modified-Since",
            ctx.get_string("last_modified"),
        );

        ctx.set_output_json(
            "request",
            &FeedFetchRequest {
                method: "GET".to_string(),
                url,
                headers,
                timeout_seconds,
            },
        );
        ctx.success()
    }
}

fn value_or_default(value: Option<String>, default_value: &str) -> String {
    match value {
        Some(value) if !value.trim().is_empty() => value,
        _ => default_value.to_string(),
    }
}

fn push_optional_header(headers: &mut Vec<FeedHttpHeader>, name: &str, value: Option<String>) {
    if let Some(value) = value {
        let value = value.trim();
        if !value.is_empty() {
            headers.push(FeedHttpHeader {
                name: name.to_string(),
                value: value.to_string(),
            });
        }
    }
}

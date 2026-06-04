use crate::discovery::{is_fetchable_http_url, normalize_feed_url};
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
        let raw_url = ctx.get_string("url").unwrap_or_default();
        let url = normalize_feed_url(&raw_url, true, true);
        ctx.info(&format!(
            "Build Feed Request input: raw_url='{}', normalized_url='{}'",
            log_value(&raw_url),
            log_value(&url)
        ));

        if raw_url.trim() != url.trim() {
            ctx.debug(&format!(
                "Build Feed Request normalized URL from '{}' to '{}'",
                log_value(&raw_url),
                log_value(&url)
            ));
        }

        if !is_fetchable_http_url(&url) {
            let error = "Feed URL must be an absolute http:// or https:// URL. Resolve relative feed links with Extract Feed Links and a Base URL before fetching.";
            ctx.error(&format!(
                "Build Feed Request failed: raw_url='{}', normalized_url='{}', error='{error}'",
                log_value(&raw_url),
                log_value(&url)
            ));
            return ctx.fail(error);
        }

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

        let header_count = headers.len();
        let request_url = url.clone();
        ctx.set_output_json(
            "request",
            &FeedFetchRequest {
                method: "GET".to_string(),
                url,
                headers,
                timeout_seconds,
            },
        );
        ctx.info(&format!(
            "Build Feed Request succeeded: url='{}', headers={}",
            log_value(&request_url),
            header_count
        ));
        ctx.finish()
    }
}

fn log_value(value: &str) -> String {
    const MAX_CHARS: usize = 160;
    let mut normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() > MAX_CHARS {
        normalized = normalized.chars().take(MAX_CHARS).collect::<String>();
        normalized.push_str("...");
    }
    normalized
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

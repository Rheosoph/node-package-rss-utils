use crate::discovery::extract_feed_links;
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct ExtractFeedLinksNode;

impl WasmNode for ExtractFeedLinksNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "extract_feed_links",
            "Extract Feed Links",
            "Finds RSS, Atom, and JSON Feed alternate links in an HTML document",
            "RSS/Discovery",
        );
        node.add_input_pin(
            "html",
            "HTML",
            "HTML document content",
            VariableType::String,
        )
        .set_default_value(json!(""));
        node.add_input_pin(
            "base_url",
            "Base URL",
            "Absolute page URL used to resolve relative feed links",
            VariableType::String,
        )
        .set_default_value(json!(""));
        node.add_output_pin(
            "feed_urls",
            "Feed URLs",
            "Discovered feed URLs",
            VariableType::String,
        )
        .set_value_type(ValueType::Array);
        node.add_output_pin(
            "feed_count",
            "Feed Count",
            "Number of discovered feed URLs",
            VariableType::Integer,
        );
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let html = ctx.get_string("html").unwrap_or_default();
        let base_url = ctx.get_string("base_url").unwrap_or_default();
        ctx.info(&format!(
            "Extract Feed Links input: html_bytes={}, base_url='{}'",
            html.len(),
            log_value(&base_url)
        ));
        if base_url.trim().is_empty() {
            ctx.warn("Extract Feed Links base_url is empty; relative feed links will be skipped");
        }

        let feed_urls = extract_feed_links(&html, &base_url);

        if !html.trim().is_empty() && feed_urls.is_empty() {
            ctx.warn("Extract Feed Links found no absolute feed URLs");
        }
        ctx.info(&format!(
            "Extract Feed Links succeeded: feed_count={}",
            feed_urls.len()
        ));

        ctx.set_output("feed_count", feed_urls.len() as i64);
        ctx.set_output_json("feed_urls", &feed_urls);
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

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
            "Page URL used to resolve relative feed links",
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
        let feed_urls = extract_feed_links(&html, &base_url);

        ctx.set_output("feed_count", feed_urls.len() as i64);
        ctx.set_output_json("feed_urls", &feed_urls);
        ctx.success()
    }
}

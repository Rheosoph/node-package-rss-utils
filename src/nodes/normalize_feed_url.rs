use crate::discovery::{is_probable_feed_url, normalize_feed_url};
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct NormalizeFeedUrlNode;

impl WasmNode for NormalizeFeedUrlNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "normalize_feed_url",
            "Normalize Feed URL",
            "Normalizes a user-supplied RSS or Atom feed URL before fetching",
            "RSS/Utilities",
        );
        node.add_input_pin("url", "URL", "Feed URL to normalize", VariableType::String)
            .set_default_value(json!(""));
        node.add_input_pin(
            "assume_https",
            "Assume HTTPS",
            "Prefix URLs without a scheme with https://",
            VariableType::Boolean,
        )
        .set_default_value(json!(true));
        node.add_input_pin(
            "strip_fragment",
            "Strip Fragment",
            "Remove URL fragments because feeds are fetched as documents",
            VariableType::Boolean,
        )
        .set_default_value(json!(true));
        node.add_output_pin(
            "normalized_url",
            "Normalized URL",
            "Normalized feed URL",
            VariableType::String,
        );
        node.add_output_pin(
            "was_changed",
            "Was Changed",
            "Whether the normalized URL differs from the input",
            VariableType::Boolean,
        );
        node.add_output_pin(
            "is_probable_feed",
            "Probable Feed",
            "Whether the URL path looks like a feed endpoint",
            VariableType::Boolean,
        );
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let raw_url = ctx.get_string("url").unwrap_or_default();
        let assume_https = ctx.get_bool("assume_https").unwrap_or(true);
        let strip_fragment = ctx.get_bool("strip_fragment").unwrap_or(true);
        let normalized_url = normalize_feed_url(&raw_url, assume_https, strip_fragment);

        ctx.set_output("was_changed", raw_url != normalized_url);
        ctx.set_output("is_probable_feed", is_probable_feed_url(&normalized_url));
        ctx.set_output("normalized_url", normalized_url);
        ctx.success()
    }
}

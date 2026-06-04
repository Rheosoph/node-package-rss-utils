use crate::formatting::feed_item_to_markdown;
use crate::types::FeedItem;
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct FeedItemToMarkdownNode;

impl WasmNode for FeedItemToMarkdownNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "feed_item_to_markdown",
            "Feed Item to Markdown",
            "Formats one normalized feed item as Markdown",
            "RSS/Formatting",
        );
        node.add_input_pin("item", "Item", "Normalized feed item", VariableType::Struct)
            .set_schema::<FeedItem>()
            .set_enforce_schema(true);
        node.add_input_pin(
            "include_link",
            "Include Link",
            "Include the original item link",
            VariableType::Boolean,
        )
        .set_default_value(json!(true));
        node.add_input_pin(
            "include_summary",
            "Include Summary",
            "Include summary text when available",
            VariableType::Boolean,
        )
        .set_default_value(json!(true));
        node.add_input_pin(
            "include_content",
            "Include Content",
            "Include full content when available",
            VariableType::Boolean,
        )
        .set_default_value(json!(false));
        node.add_output_pin(
            "markdown",
            "Markdown",
            "Markdown representation of the feed item",
            VariableType::String,
        );
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let item: FeedItem = ctx.get_input_as("item").unwrap_or_default();
        let markdown = feed_item_to_markdown(
            &item,
            ctx.get_bool("include_link").unwrap_or(true),
            ctx.get_bool("include_summary").unwrap_or(true),
            ctx.get_bool("include_content").unwrap_or(false),
        );

        ctx.set_output("markdown", markdown);
        ctx.success()
    }
}

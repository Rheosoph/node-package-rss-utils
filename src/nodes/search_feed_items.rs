use crate::feed_item_pins::{add_items_input, add_items_output, set_items_outputs};
use crate::filtering::search_feed_items;
use crate::types::FeedItem;
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct SearchFeedItemsNode;

impl WasmNode for SearchFeedItemsNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "search_feed_items",
            "Search Feed Items",
            "Keeps feed items whose text fields contain a query",
            "RSS/Items",
        );
        add_items_input(&mut node);
        node.add_input_pin(
            "query",
            "Query",
            "Case-insensitive search across title, link, summary, content, and author",
            VariableType::String,
        )
        .set_default_value(json!(""));
        add_items_output(&mut node, "matched_items", "Matched Items");
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let items: Vec<FeedItem> = ctx.get_input_as("items").unwrap_or_default();
        let query = ctx.get_string("query").unwrap_or_default();
        let matched_items = search_feed_items(items, &query);
        set_items_outputs(&mut ctx, "matched_items", &matched_items);
        ctx.success()
    }
}

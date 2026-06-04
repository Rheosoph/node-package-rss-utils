use crate::feed_item_pins::{add_items_input, add_items_output, set_items_outputs};
use crate::filtering::limit_feed_items;
use crate::types::FeedItem;
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct LimitFeedItemsNode;

impl WasmNode for LimitFeedItemsNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "limit_feed_items",
            "Limit Feed Items",
            "Keeps the first N feed items",
            "RSS/Items",
        );
        add_items_input(&mut node);
        node.add_input_pin(
            "limit",
            "Limit",
            "Maximum number of items to output; zero means no limit",
            VariableType::Integer,
        )
        .set_default_value(json!(0));
        add_items_output(&mut node, "limited_items", "Limited Items");
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let items: Vec<FeedItem> = ctx.get_input_as("items").unwrap_or_default();
        let limit = ctx.get_i64("limit").unwrap_or(0).max(0) as usize;
        let limited_items = limit_feed_items(items, limit);
        set_items_outputs(&mut ctx, "limited_items", &limited_items);
        ctx.success()
    }
}

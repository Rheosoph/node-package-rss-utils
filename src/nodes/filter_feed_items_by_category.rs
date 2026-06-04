use crate::feed_item_pins::{add_items_input, add_items_output, set_items_outputs};
use crate::filtering::filter_feed_items_by_category;
use crate::types::FeedItem;
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct FilterFeedItemsByCategoryNode;

impl WasmNode for FilterFeedItemsByCategoryNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "filter_feed_items_by_category",
            "Filter Feed Items by Category",
            "Keeps feed items with a matching category term",
            "RSS/Items",
        );
        add_items_input(&mut node);
        node.add_input_pin(
            "category",
            "Category",
            "Exact category term to keep; comparison is case-insensitive",
            VariableType::String,
        )
        .set_default_value(json!(""));
        add_items_output(&mut node, "filtered_items", "Filtered Items");
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let items: Vec<FeedItem> = ctx.get_input_as("items").unwrap_or_default();
        let category = ctx.get_string("category").unwrap_or_default();
        let filtered_items = filter_feed_items_by_category(items, &category);
        set_items_outputs(&mut ctx, "filtered_items", &filtered_items);
        ctx.success()
    }
}

use crate::feed_item_pins::{add_items_input, add_items_output, set_items_outputs};
use crate::filtering::dedupe_feed_items;
use crate::types::FeedItem;
use flow_like_wasm_sdk::*;

#[register_node]
#[derive(Default)]
pub struct DedupeFeedItemsNode;

impl WasmNode for DedupeFeedItemsNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "dedupe_feed_items",
            "Dedupe Feed Items",
            "Removes repeated feed items by id, link, or title plus date",
            "RSS/Items",
        );
        add_items_input(&mut node);
        add_items_output(&mut node, "deduped_items", "Deduped Items");
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let items: Vec<FeedItem> = ctx.get_input_as("items").unwrap_or_default();
        let deduped_items = dedupe_feed_items(items);
        set_items_outputs(&mut ctx, "deduped_items", &deduped_items);
        ctx.success()
    }
}

use crate::types::FeedItem;
use flow_like_wasm_sdk::*;

pub(crate) fn add_items_input(node: &mut NodeDefinition) {
    node.add_input_pin(
        "items",
        "Items",
        "Normalized feed items",
        VariableType::Struct,
    )
    .set_schema::<FeedItem>()
    .set_value_type(ValueType::Array)
    .set_enforce_schema(true);
}

pub(crate) fn add_items_output(node: &mut NodeDefinition, name: &str, friendly_name: &str) {
    node.add_output_pin(
        name,
        friendly_name,
        "Output feed items",
        VariableType::Struct,
    )
    .set_schema::<FeedItem>()
    .set_value_type(ValueType::Array)
    .set_enforce_schema(true);
    node.add_output_pin(
        "item_count",
        "Item Count",
        "Number of output items",
        VariableType::Integer,
    );
}

pub(crate) fn set_items_outputs(ctx: &mut Context, items_pin: &str, items: &[FeedItem]) {
    ctx.set_output("item_count", items.len() as i64);
    ctx.set_output_json(items_pin, &items);
}

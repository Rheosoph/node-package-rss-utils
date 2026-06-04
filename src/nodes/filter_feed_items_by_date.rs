use crate::dates::input_date_value_to_string;
use crate::feed_item_pins::{add_items_input, add_items_output, set_items_outputs};
use crate::filtering::{filter_feed_items_by_date, FeedItemDateFilter};
use crate::types::FeedItem;
use flow_like_wasm_sdk::*;

const DATE_BOUND_DESCRIPTION: &str = "Optional inclusive release-date bound. Accepts Flow-Like date values plus feed date text such as RFC3339, RFC2822, HTTP-date, Unix timestamps, YYYY, YYYY-MM, YYYY-MM-DD, and named dates.";

#[register_node]
#[derive(Default)]
pub struct FilterFeedItemsByDateNode;

impl WasmNode for FilterFeedItemsByDateNode {
    fn get_node(&self) -> NodeDefinition {
        let mut node = NodeDefinition::new(
            "filter_feed_items_by_date",
            "Filter Feed Items by Date",
            "Keeps feed items inside an inclusive release-date window",
            "RSS/Items",
        );
        add_items_input(&mut node);
        add_date_inputs(&mut node);
        add_items_output(&mut node, "filtered_items", "Filtered Items");
        node
    }

    fn run(&self, mut ctx: Context) -> ExecutionResult {
        let items: Vec<FeedItem> = ctx.get_input_as("items").unwrap_or_default();
        let input_count = items.len();
        let released_from = input_date_value_to_string(ctx.get_input("released_from"));
        let released_to = input_date_value_to_string(ctx.get_input("released_to"));
        let date_field = ctx.get_string("date_field").unwrap_or_default();
        let include_undated = ctx.get_bool("include_undated").unwrap_or(false);

        ctx.info(&format!(
            "Filter Feed Items by Date input: items={input_count}, released_from='{}', released_to='{}', date_field='{}', include_undated={include_undated}",
            log_value(&released_from),
            log_value(&released_to),
            log_value(&date_field)
        ));

        let filtered_items = match filter_feed_items_by_date(
            items,
            FeedItemDateFilter {
                released_from: &released_from,
                released_to: &released_to,
                date_field: &date_field,
                include_undated,
            },
        ) {
            Ok(items) => items,
            Err(error) => {
                ctx.error(&format!(
                    "Filter Feed Items by Date failed: items={input_count}, released_from='{}', released_to='{}', date_field='{}', include_undated={include_undated}, error='{error}'",
                    log_value(&released_from),
                    log_value(&released_to),
                    log_value(&date_field)
                ));
                return ctx.fail(error);
            }
        };

        if input_count > 0 && filtered_items.is_empty() {
            ctx.warn(&format!(
                "Filter Feed Items by Date returned no items from {input_count} input item(s)"
            ));
        }
        ctx.info(&format!(
            "Filter Feed Items by Date succeeded: input_items={input_count}, output_items={}",
            filtered_items.len()
        ));

        set_items_outputs(&mut ctx, "filtered_items", &filtered_items);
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

fn add_date_inputs(node: &mut NodeDefinition) {
    node.add_input_pin(
        "released_from",
        "Released From",
        DATE_BOUND_DESCRIPTION,
        VariableType::Date,
    );
    node.add_input_pin(
        "released_to",
        "Released To",
        "Optional inclusive upper bound. Date-only values include the whole day, month, or year.",
        VariableType::Date,
    );
    node.add_input_pin(
        "date_field",
        "Date Field",
        "Item date to compare against the release-date bounds",
        VariableType::String,
    )
    .set_default_value(json!("release_date"))
    .set_valid_values(vec![
        "release_date".to_string(),
        "published".to_string(),
        "updated".to_string(),
        "any".to_string(),
    ]);
    node.add_input_pin(
        "include_undated",
        "Include Undated",
        "Keep items with no parseable date when a date bound is active",
        VariableType::Boolean,
    )
    .set_default_value(json!(false));
}

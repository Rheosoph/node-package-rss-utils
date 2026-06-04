use crate::types::FeedItem;

pub(crate) fn feed_item_to_markdown(
    item: &FeedItem,
    include_link: bool,
    include_summary: bool,
    include_content: bool,
) -> String {
    let title = if item.title.trim().is_empty() {
        "Untitled"
    } else {
        item.title.trim()
    };
    let mut lines = vec![format!("## {title}")];

    if include_link {
        if let Some(link) = item
            .link
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            lines.push(format!("[Open original]({})", link.trim()));
        }
    }

    if let Some(release_date) = item
        .release_date
        .as_deref()
        .or(item.published.as_deref())
        .filter(|value| !value.trim().is_empty())
    {
        lines.push(format!("Released: {}", release_date.trim()));
    }

    if let Some(author) = item
        .author
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        lines.push(format!("Author: {}", author.trim()));
    }

    if !item.categories.is_empty() {
        lines.push(format!("Categories: {}", item.categories.join(", ")));
    }

    if include_summary {
        if let Some(summary) = item
            .summary
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            lines.push(summary.trim().to_string());
        }
    }

    if include_content {
        if let Some(content) = item
            .content
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            lines.push(content.trim().to_string());
        }
    }

    lines.join("\n\n")
}

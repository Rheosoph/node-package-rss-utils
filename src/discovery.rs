use std::collections::HashSet;

use url::Url;

pub(crate) fn normalize_feed_url(
    raw_url: &str,
    assume_https: bool,
    strip_fragment: bool,
) -> String {
    let mut url = raw_url.trim().to_string();

    if strip_fragment {
        if let Some(fragment_start) = url.find('#') {
            url.truncate(fragment_start);
        }
    }

    if assume_https && !url.is_empty() && !has_explicit_url_scheme(&url) {
        if let Some(protocol_relative) = url.strip_prefix("//") {
            url = format!("https://{protocol_relative}");
        } else if !url.starts_with('/') {
            url = format!("https://{url}");
        }
    }

    url
}

fn has_explicit_url_scheme(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once("://") else {
        return false;
    };
    !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

pub(crate) fn is_fetchable_http_url(url: &str) -> bool {
    Url::parse(url.trim())
        .map(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
        .unwrap_or(false)
}

pub(crate) fn is_probable_feed_url(url: &str) -> bool {
    let lower_url = url.to_ascii_lowercase();
    lower_url.ends_with(".rss")
        || lower_url.ends_with(".atom")
        || lower_url.ends_with(".xml")
        || lower_url.ends_with(".json")
        || lower_url.contains("/feed")
        || lower_url.contains("rss")
        || lower_url.contains("atom")
}

pub(crate) fn extract_feed_links(html: &str, base_url: &str) -> Vec<String> {
    let lower_html = html.to_ascii_lowercase();
    let base_url = normalize_base_url(base_url);
    let mut cursor = 0;
    let mut links = Vec::new();
    let mut seen = HashSet::new();

    while let Some(offset) = lower_html[cursor..].find("<link") {
        let start = cursor + offset;
        let end = lower_html[start..]
            .find('>')
            .map(|tag_end| start + tag_end + 1)
            .unwrap_or(html.len());
        let tag = &html[start..end];
        let lower_tag = &lower_html[start..end];

        if lower_tag.contains("alternate")
            && (lower_tag.contains("application/rss+xml")
                || lower_tag.contains("application/atom+xml")
                || lower_tag.contains("application/feed+json")
                || lower_tag.contains("text/xml")
                || lower_tag.contains("rss")
                || lower_tag.contains("atom")
                || lower_tag.contains("jsonfeed"))
        {
            if let Some(href) = tag_attr(tag, "href") {
                let resolved = resolve_url(&base_url, href.trim());
                if is_fetchable_http_url(&resolved) && seen.insert(resolved.to_ascii_lowercase()) {
                    links.push(resolved);
                }
            }
        }

        if end >= html.len() {
            break;
        }
        cursor = end;
    }

    links
}

fn tag_attr(tag: &str, attr_name: &str) -> Option<String> {
    let lower_tag = tag.to_ascii_lowercase();
    let attr = attr_name.to_ascii_lowercase();
    let mut cursor = 0;

    while let Some(offset) = lower_tag[cursor..].find(&attr) {
        let start = cursor + offset;
        let after_name_start = start + attr.len();
        if !is_attr_boundary(&lower_tag, start, after_name_start) {
            cursor = after_name_start;
            continue;
        }

        let after_name = tag[after_name_start..].trim_start();
        let Some(after_equals) = after_name.strip_prefix('=') else {
            cursor = after_name_start;
            continue;
        };
        let value = after_equals.trim_start();
        let first_char = value.chars().next()?;

        if first_char == '"' || first_char == '\'' {
            let content = &value[first_char.len_utf8()..];
            let end = content.find(first_char)?;
            return Some(content[..end].to_string());
        }

        let end = value
            .find(|c: char| c.is_ascii_whitespace() || c == '>')
            .unwrap_or(value.len());
        return Some(value[..end].to_string());
    }

    None
}

fn is_attr_boundary(value: &str, start: usize, end: usize) -> bool {
    let before_is_boundary = start == 0
        || value[..start]
            .chars()
            .next_back()
            .map(|c| c.is_ascii_whitespace() || c == '<')
            .unwrap_or(true);
    let after_is_boundary = value[end..]
        .chars()
        .next()
        .map(|c| c.is_ascii_whitespace() || c == '=')
        .unwrap_or(true);

    before_is_boundary && after_is_boundary
}

pub(crate) fn resolve_url(base_url: &str, href: &str) -> String {
    let href = href.trim();
    if href.is_empty() {
        return String::new();
    }

    if Url::parse(href).is_ok() {
        return href.to_string();
    }

    if let Some(protocol_relative) = href.strip_prefix("//") {
        let scheme = Url::parse(base_url)
            .ok()
            .map(|url| url.scheme().to_string())
            .filter(|scheme| matches!(scheme.as_str(), "http" | "https"))
            .unwrap_or_else(|| "https".to_string());
        return format!("{scheme}://{protocol_relative}");
    }

    let base_url = normalize_base_url(base_url);
    if let Ok(base_url) = Url::parse(&base_url) {
        if let Ok(resolved) = base_url.join(href) {
            return resolved.to_string();
        }
    }

    href.to_string()
}

fn normalize_base_url(base_url: &str) -> String {
    let mut base_url = base_url.trim().to_string();
    if let Some(fragment_start) = base_url.find('#') {
        base_url.truncate(fragment_start);
    }

    if base_url.is_empty() || base_url.starts_with('/') {
        return base_url;
    }

    if !has_explicit_url_scheme(&base_url) {
        base_url = format!("https://{base_url}");
    }

    base_url
}

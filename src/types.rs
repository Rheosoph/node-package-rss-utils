use flow_like_wasm_sdk::{schemars, JsonSchema};

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize, JsonSchema)]
pub struct FeedHttpHeader {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize, JsonSchema)]
pub struct FeedFetchRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<FeedHttpHeader>,
    pub timeout_seconds: u32,
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize, JsonSchema)]
pub struct FeedMetadata {
    pub id: Option<String>,
    pub title: Option<String>,
    pub link: Option<String>,
    pub source_url: Option<String>,
    pub description: Option<String>,
    pub feed_type: String,
    pub language: Option<String>,
    pub published: Option<String>,
    pub updated: Option<String>,
    pub item_count: u64,
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize, JsonSchema)]
pub struct FeedItem {
    pub id: Option<String>,
    pub title: String,
    pub link: Option<String>,
    pub author: Option<String>,
    pub published: Option<String>,
    pub updated: Option<String>,
    pub release_date: Option<String>,
    pub release_timestamp: Option<i64>,
    pub date_source: Option<String>,
    pub summary: Option<String>,
    pub content: Option<String>,
    pub categories: Vec<String>,
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize, JsonSchema)]
pub struct ParsedFeed {
    pub feed: FeedMetadata,
    pub items: Vec<FeedItem>,
    pub warnings: Vec<String>,
}

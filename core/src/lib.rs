mod error;
mod markdown;
mod translate;
mod wiki;

#[cfg(target_arch = "wasm32")]
mod wasm;

use serde::Serialize;

pub use crate::error::Error;
pub use crate::markdown::StubbedPage;
pub use crate::translate::translate_with_openai;
pub use crate::wiki::{
    glossary_markdown, LinkTableFetcher, LinkTableRow, RawFetcher, StubbedPageFetcher,
};

use crate::wiki::wikipedia_client;

/// Fetches a page's parsed wikitext and links from the MediaWiki API.
async fn fetch_page_response(lang: &str, page: &str) -> std::result::Result<String, String> {
    let client = wikipedia_client(lang)
        .await
        .map_err(|err| err.to_string())?;

    let resp = client
        .get_value(&[
            ("action", "parse"),
            ("page", page),
            ("prop", "wikitext|links"),
            ("format", "json"),
            ("origin", "*"),
        ])
        .await
        .map_err(|err| err.to_string())?;

    Ok(resp.to_string())
}

/// Fetches a stubbed page and its glossary link table as JSON.
async fn fetch_stubbed_page_json(
    lang: &str,
    page: &str,
    whitelist: &[&str],
) -> std::result::Result<String, String> {
    let stubbed_page = StubbedPageFetcher::new(lang)
        .await
        .map_err(|error| error.to_string())?
        .get_stubbed_page_with_whitelist(page, whitelist)
        .await
        .map_err(|error| error.to_string())?;
    let links = LinkTableFetcher::new(lang)
        .await
        .map_err(|error| error.to_string())?
        .get_langlink_table(page)
        .await
        .map_err(|error| error.to_string())?;

    #[derive(Serialize)]
    struct StubbedPageResponse {
        #[serde(flatten)]
        page: StubbedPage,
        links: Vec<LinkTableRow>,
    }

    serde_json::to_string(&StubbedPageResponse {
        page: stubbed_page,
        links,
    })
    .map_err(|error| error.to_string())
}

/// Restores a stubbed page's JSON back to MediaWiki wikitext.
fn restub_page_json(stubbed_page_json: &str) -> std::result::Result<String, String> {
    Ok(markdown::restub_page(&StubbedPage::from_json(
        stubbed_page_json,
    )?))
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_page(lang: &str, page: &str) -> std::result::Result<String, String> {
    fetch_page_response(lang, page).await
}

/// Fetches a stubbed page using the fallback core whitelist. The web UI uses
/// [`fetch_stubbed_page_with_whitelist`] with its editable list.
#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_stubbed_page(lang: &str, page: &str) -> std::result::Result<String, String> {
    fetch_stubbed_page_json(lang, page, markdown::TEMPLATE_WHITELIST).await
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_stubbed_page_with_whitelist(
    lang: &str,
    page: &str,
    whitelist: &[&str],
) -> std::result::Result<String, String> {
    fetch_stubbed_page_json(lang, page, whitelist).await
}

#[cfg(not(target_arch = "wasm32"))]
pub fn restub_page(stubbed_page_json: &str) -> std::result::Result<String, String> {
    restub_page_json(stubbed_page_json)
}

#[cfg(test)]
mod tests {
    use super::{fetch_page, restub_page_json, StubbedPage};
    use crate::markdown::{pipeline_without_fetcher_with_whitelist, TEMPLATE_WHITELIST};
    use std::collections::HashMap;
    use std::time::Duration;

    #[tokio::test]
    async fn fetch_english_hello_page() {
        let response = fetch_page("en", "hello")
            .await
            .expect("Wiktionary request should succeed");

        assert!(
            response.contains("\"wikitext\""),
            "expected a parse response containing wikitext, got: {response}"
        );
    }

    #[tokio::test]
    async fn fetch_page_finishes_within_15_seconds() {
        let result = tokio::time::timeout(Duration::from_secs(15), fetch_page("en", "hello")).await;

        assert!(
            result.is_ok(),
            "fetch_page did not finish within 15 seconds"
        );
    }

    #[test]
    fn restub_page_json_restores_stubbed_wikitext() {
        let page = StubbedPage {
            stubbed: "== Title ==".to_string(),
            stub_data: HashMap::new(),
            template_whitelist: Vec::new(),
        };
        let json = page.to_json().unwrap();

        assert_eq!(restub_page_json(&json).unwrap(), "== Title ==");
    }

    #[tokio::test]
    async fn real_page_restub_has_no_leftover_xml() {
        let client = crate::wiki::wikipedia_client("en").await.unwrap();
        let fetcher = crate::wiki::RawFetcher::new(client);
        let wikitext = fetcher.fetch_wikitext("Kimchi").await.unwrap();
        let pipeline = pipeline_without_fetcher_with_whitelist(TEMPLATE_WHITELIST);
        let page = StubbedPage::from_wikitext_with_pipeline(
            wikitext.as_str(),
            TEMPLATE_WHITELIST,
            &pipeline,
        )
        .await;
        let restored = page.restub();

        // infoboxes have a space in their name, so they stay inline inside a
        // `<template>` / `<template-m>` wrapper instead of the saved-template map.
        assert!(
            page.stubbed.contains("<template name=\"Infobox food\"")
                || page.stubbed.contains("<template-m name=\"Infobox food\"")
        );
        assert!(!page
            .stub_data
            .keys()
            .any(|key| key.starts_with("Infobox food#")));
        assert!(!restored.contains("<template"));
        assert!(!restored.contains("&lt;"));
        assert!(!restored.contains("&gt;"));
    }
}

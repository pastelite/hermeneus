use wasm_bindgen::prelude::*;

use crate::wiki::{glossary_markdown, LinkTableRow};
use crate::{fetch_page_response, fetch_stubbed_page_json, restub_page_json};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console)]
    fn log(s: &str);
}

#[wasm_bindgen(start)]
pub fn test_bindgen() {
    log("Wiktionary WASM loaded");
}

/// Fetches a page's parsed wikitext and links.
#[wasm_bindgen]
pub async fn fetch_page(lang: &str, page: &str) -> Result<String, JsValue> {
    fetch_page_response(lang, page)
        .await
        .map_err(|err| JsValue::from_str(&err))
}

/// Fetches a stubbed page and its glossary link table as JSON.
///
/// `whitelist` is a newline-separated list of template name patterns that
/// should stay inline in the Markdown output.
#[wasm_bindgen]
pub async fn fetch_stubbed_page(
    lang: &str,
    page: &str,
    whitelist: &str,
) -> Result<String, JsValue> {
    let whitelist = parse_template_whitelist(whitelist);
    let whitelist: Vec<&str> = whitelist.iter().map(String::as_str).collect();
    fetch_stubbed_page_json(lang, page, &whitelist)
        .await
        .map_err(|error| JsValue::from_str(&error))
}

/// Splits a newline-separated template whitelist into individual patterns.
/// Blank lines are ignored, and each line is trimmed.
fn parse_template_whitelist(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
        .map(str::to_string)
        .collect()
}

/// Restores a stubbed page's JSON back to MediaWiki wikitext.
#[wasm_bindgen]
pub fn restub_page(stubbed_page_json: &str) -> Result<String, JsValue> {
    restub_page_json(stubbed_page_json).map_err(|error| JsValue::from_str(&error))
}

/// Formats a glossary JSON array as the Markdown table used in translation
/// prompts.
#[wasm_bindgen]
pub fn get_glossary(links_json: &str) -> Result<String, JsValue> {
    let links: Vec<LinkTableRow> =
        serde_json::from_str(links_json).map_err(|error| JsValue::from_str(&error.to_string()))?;
    Ok(glossary_markdown(&links))
}

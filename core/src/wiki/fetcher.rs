use mwapi::Client as MWClient;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::Result;

/// MediaWiki's maximum number of titles accepted in one `titles` request.
pub const MAX_TITLES_PER_REQUEST: usize = 50;

pub struct RawFetcher {
    client: MWClient,
}

impl Clone for RawFetcher {
    fn clone(&self) -> Self {
        Self {
            client: self.client.clone(),
        }
    }
}

impl RawFetcher {
    /// Creates a raw fetcher from an existing MediaWiki client.
    pub fn new(client: MWClient) -> Self {
        Self { client }
    }

    /// Fetches all links reported for each requested page.
    ///
    /// MediaWiki redirects are followed, so links are collected from the resolved page.
    /// The returned [`Link`]s retain their source page title and namespace. One API
    /// request is made for each requested page.
    pub async fn fetch_links(&self, page_titles: &[&str]) -> Result<Vec<Link>> {
        let mut links = Vec::new();

        for page_title in page_titles {
            let response = self
                .client
                .get_value(&[
                    ("action", "parse"),
                    ("page", page_title),
                    ("prop", "links"),
                    ("redirects", "1"),
                    ("formatversion", "2"),
                    ("format", "json"),
                    ("origin", "*"),
                ])
                .await?;

            links.extend(parse_links(&response)?);
        }

        Ok(links)
    }

    /// Fetches the Thai language link for each requested page, if one exists.
    ///
    /// This queries language links on the requested pages themselves; it does not
    /// inspect links contained in those pages. MediaWiki redirects are followed, and
    /// each result's [`LangLink::page_title`] is the resolved source page title.
    pub async fn fetch_langlinks(&self, page_titles: &[&str]) -> Result<Vec<LangLink>> {
        self.fetch_langlinks_for_language(page_titles, "th").await
    }

    /// Fetches language links in `lang` for each requested page, if one exists.
    ///
    /// This queries language links on the requested pages themselves; it does not
    /// inspect links contained in those pages. MediaWiki redirects are followed, and
    /// each result's [`LangLink::page_title`] is the resolved source page title.
    pub async fn fetch_langlinks_for_language(
        &self,
        page_titles: &[&str],
        lang: &str,
    ) -> Result<Vec<LangLink>> {
        let mut langlinks = Vec::new();

        for titles in page_titles.chunks(MAX_TITLES_PER_REQUEST) {
            let formatted_titles = titles.join("|");

            let response = self
                .client
                .get_value(&[
                    ("action", "query"),
                    ("titles", &formatted_titles),
                    ("prop", "langlinks"),
                    ("lllang", lang),
                    ("lllimit", "max"),
                    ("redirects", "1"),
                    ("formatversion", "2"),
                    ("format", "json"),
                    ("origin", "*"),
                ])
                .await?;

            langlinks.extend(parse_langlinks(&response)?);
        }

        Ok(langlinks)
    }

    /// Resolves each requested title through MediaWiki normalization and
    /// redirects to its canonical title.
    ///
    /// Missing pages keep their (normalized) requested title with
    /// [`ResolvedTitle::missing`] set.
    pub async fn fetch_resolved_titles(&self, page_titles: &[&str]) -> Result<Vec<ResolvedTitle>> {
        let mut resolved = Vec::new();

        for titles in page_titles.chunks(MAX_TITLES_PER_REQUEST) {
            let formatted_titles = titles.join("|");

            let response = self
                .client
                .get_value(&[
                    ("action", "query"),
                    ("titles", &formatted_titles),
                    ("redirects", "1"),
                    ("formatversion", "2"),
                    ("format", "json"),
                    ("origin", "*"),
                ])
                .await?;

            resolved.extend(parse_resolved_titles(&response, titles)?);
        }

        Ok(resolved)
    }

    /// Fetches each requested title resolved through redirects, translated
    /// when possible: the Thai title of the resolved page if one exists,
    /// otherwise its canonical title, otherwise the requested title.
    ///
    /// Titles are fetched in batches of [`MAX_TITLES_PER_REQUEST`]; the
    /// returned map is keyed by the requested title as passed in.
    pub async fn fetch_resolved_translated_titles(
        &self,
        page_titles: &[&str],
    ) -> Result<std::collections::HashMap<String, String>> {
        let resolved = self.fetch_resolved_titles(page_titles).await?;
        let langlinks = self.fetch_langlinks(page_titles).await?;
        Ok(build_resolved_translated_titles(
            page_titles,
            &resolved,
            &langlinks,
        ))
    }

    /// Fetches the wikitext of a page, following MediaWiki redirects.
    pub async fn fetch_wikitext(&self, page: &str) -> Result<String> {
        let response = self
            .client
            .get_value(&[
                ("action", "parse"),
                ("page", page),
                ("prop", "wikitext"),
                ("redirects", "1"),
                ("format", "json"),
                ("origin", "*"),
            ])
            .await?;

        Ok(response["parse"]["wikitext"]
            .as_str()
            .ok_or_else(|| "MediaWiki response did not contain wikitext".to_string())?
            .to_string())
    }
}

/// Composes redirect resolution and Thai langlinks into a
/// `requested title -> translated title` map: Thai title of the
/// redirect-resolved page if present, else the resolved title itself.
fn build_resolved_translated_titles(
    requested: &[&str],
    resolved: &[ResolvedTitle],
    langlinks: &[LangLink],
) -> std::collections::HashMap<String, String> {
    use std::collections::HashMap as StdHashMap;

    let canonical_by_requested: StdHashMap<&str, &str> = resolved
        .iter()
        .map(|resolved| (resolved.requested_title.as_str(), resolved.title.as_str()))
        .collect();
    let thai_by_canonical: StdHashMap<&str, &str> = langlinks
        .iter()
        .map(|langlink| (langlink.page_title.as_str(), langlink.title.as_str()))
        .collect();

    requested
        .iter()
        .map(|title| {
            let canonical = canonical_by_requested.get(title).copied().unwrap_or(title);
            let translated_title = thai_by_canonical
                .get(canonical)
                .copied()
                .unwrap_or(canonical);
            ((*title).to_string(), translated_title.to_string())
        })
        .collect()
}

fn parse_links(response: &Value) -> Result<Vec<Link>> {
    let page = &response["parse"];
    let page_title = page["title"]
        .as_str()
        .ok_or_else(|| "MediaWiki page did not contain a title".to_string())?;
    let page_links = page["links"]
        .as_array()
        .ok_or_else(|| "MediaWiki response did not contain a links array".to_string())?;

    page_links
        .iter()
        .map(|link| {
            let namespace = link["ns"]
                .as_i64()
                .ok_or_else(|| "MediaWiki link did not contain a namespace".to_string())?;
            let title = link["title"]
                .as_str()
                .ok_or_else(|| "MediaWiki link did not contain a title".to_string())?;
            Ok(Link {
                page_title: page_title.to_string(),
                namespace,
                title: title.to_string(),
                // MediaWiki represents existence by including the `exists` key;
                // its value is not guaranteed to be a JSON boolean.
                exists: link.get("exists").is_some(),
            })
        })
        .collect()
}

fn parse_langlinks(response: &Value) -> Result<Vec<LangLink>> {
    let pages = response["query"]["pages"]
        .as_array()
        .ok_or_else(|| "MediaWiki response did not contain a pages array".to_string())?;

    let mut langlinks = Vec::new();
    for page in pages {
        let Some(page_langlinks) = page["langlinks"].as_array() else {
            continue;
        };
        let page_title = page["title"]
            .as_str()
            .ok_or_else(|| "MediaWiki page did not contain a title".to_string())?;

        for link in page_langlinks {
            let title = link["title"]
                .as_str()
                .ok_or_else(|| "MediaWiki language link did not contain a title".to_string())?;
            let lang = link["lang"]
                .as_str()
                .ok_or_else(|| "MediaWiki language link did not contain a language".to_string())?;
            langlinks.push(LangLink {
                page_title: page_title.to_string(),
                title: title.to_string(),
                lang: lang.to_string(),
            });
        }
    }

    Ok(langlinks)
}

/// A link reported by MediaWiki for a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The resolved source page whose links were fetched.
    pub page_title: String,
    /// The link target's MediaWiki title.
    pub title: String,
    /// The target namespace ID (`0` is the main/article namespace).
    pub namespace: i64,
    /// Whether MediaWiki marked the target page as existing.
    pub exists: bool,
}

/// Applies MediaWiki `normalized`/`redirects` mappings from a query response
/// to each requested title, marking titles whose page is missing.
fn parse_resolved_titles(response: &Value, requested: &[&str]) -> Result<Vec<ResolvedTitle>> {
    use std::collections::HashMap as StdHashMap;

    let query = &response["query"];
    let pages = query["pages"]
        .as_array()
        .ok_or_else(|| "MediaWiki response did not contain a pages array".to_string())?;

    let mut chain: StdHashMap<String, String> = StdHashMap::new();
    for key in ["normalized", "redirects"] {
        if let Some(entries) = query[key].as_array() {
            for entry in entries {
                if let (Some(from), Some(to)) = (entry["from"].as_str(), entry["to"].as_str()) {
                    chain.insert(from.to_string(), to.to_string());
                }
            }
        }
    }

    let missing_by_title: StdHashMap<&str, bool> = pages
        .iter()
        .filter_map(|page| page["title"].as_str())
        .map(|title| {
            let page = pages
                .iter()
                .find(|page| page["title"].as_str() == Some(title))
                .expect("title came from a page in this response");
            (title, page.get("missing").is_some())
        })
        .collect();

    Ok(requested
        .iter()
        .map(|title| {
            let mut resolved_title = (*title).to_string();
            // Bounded walk: redirect chains terminate at a canonical page,
            // but never loop forever on a malformed response.
            for _ in 0..32 {
                match chain.get(&resolved_title) {
                    Some(next) => resolved_title = next.clone(),
                    None => break,
                }
            }
            let missing = missing_by_title
                .get(resolved_title.as_str())
                .copied()
                .unwrap_or(true);
            ResolvedTitle {
                requested_title: (*title).to_string(),
                title: resolved_title,
                missing,
            }
        })
        .collect())
}

/// A requested title after MediaWiki normalization and redirect resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedTitle {
    /// The title as requested.
    pub requested_title: String,
    /// The canonical title the request resolved to.
    pub title: String,
    /// Whether no page exists at the resolved title.
    pub missing: bool,
}

/// A page's link to its corresponding page in another language.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LangLink {
    /// The resolved title of the source page on this wiki.
    pub page_title: String,
    /// The target page title in `lang`.
    pub title: String,
    /// The target page's language code.
    pub lang: String,
}

#[cfg(test)]
mod tests {
    use super::{
        build_resolved_translated_titles, parse_langlinks, parse_links, parse_resolved_titles,
        LangLink, RawFetcher, ResolvedTitle,
    };
    use crate::wiki::client::wikipedia_client;
    use serde_json::json;

    #[tokio::test]
    async fn new_builds_client_for_language() {
        let client = wikipedia_client("en").await.unwrap();
        let _fetcher = RawFetcher::new(client);
    }

    #[tokio::test]
    async fn fetch_links_follows_redirects() {
        let client = wikipedia_client("en").await.unwrap();
        let fetcher = RawFetcher::new(client);

        let multiple_page_links = fetcher.fetch_links(&["Hello", "World"]).await.unwrap();
        assert!(multiple_page_links
            .iter()
            .any(|link| link.page_title == "Hello"));
        assert!(multiple_page_links
            .iter()
            .any(|link| link.page_title == "World"));

        let redirected_links = fetcher.fetch_links(&["Hello world"]).await.unwrap();
        let canonical_links = fetcher.fetch_links(&["Hello, world"]).await.unwrap();
        assert!(!redirected_links.is_empty());
        assert!(redirected_links
            .iter()
            .all(|link| link.page_title == "Hello, world"));
        assert_eq!(
            redirected_links
                .iter()
                .map(|link| &link.title)
                .collect::<Vec<_>>(),
            canonical_links
                .iter()
                .map(|link| &link.title)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn parses_all_links_and_preserves_namespace_and_existence() {
        let response = json!({
            "parse": {
                "title": "Flower",
                "links": [
                    { "ns": 0, "title": "Petal", "exists": "" },
                    { "ns": 0, "title": "Rose" },
                    { "ns": 6, "title": "File:Flower.jpg" }
                ]
            }
        });

        let links = parse_links(&response).unwrap();

        assert_eq!(
            links,
            vec![
                super::Link {
                    page_title: "Flower".to_string(),
                    title: "Petal".to_string(),
                    namespace: 0,
                    exists: true,
                },
                super::Link {
                    page_title: "Flower".to_string(),
                    title: "Rose".to_string(),
                    namespace: 0,
                    exists: false,
                },
                super::Link {
                    page_title: "Flower".to_string(),
                    title: "File:Flower.jpg".to_string(),
                    namespace: 6,
                    exists: false,
                },
            ]
        );
    }

    #[test]
    fn parse_links_errors_when_the_page_title_is_missing() {
        let response = json!({
            "parse": {
                "links": [{ "ns": 0, "title": "Petal" }]
            }
        });

        let error = parse_links(&response).unwrap_err();

        assert_eq!(error.to_string(), "MediaWiki page did not contain a title");
    }

    #[tokio::test]
    async fn fetch_langlinks_follows_redirects() {
        let client = wikipedia_client("en").await.unwrap();
        let fetcher = RawFetcher::new(client);

        let redirected_langlinks = fetcher.fetch_langlinks(&["Hello world"]).await.unwrap();
        let canonical_langlinks = fetcher.fetch_langlinks(&["Hello, world"]).await.unwrap();
        assert_eq!(redirected_langlinks.len(), 1);
        let redirected_langlink = redirected_langlinks
            .iter()
            .find(|link| link.page_title == "Hello, world" && link.lang == "th")
            .expect("redirect alias should use the target page's Thai language link");
        let canonical_langlink = canonical_langlinks
            .iter()
            .find(|link| link.page_title == "Hello, world" && link.lang == "th")
            .expect("canonical page should have a Thai language link");
        assert_eq!(redirected_langlink.title, canonical_langlink.title);
    }

    #[test]
    fn parses_only_langlinks_attached_to_the_requested_page_results() {
        let response = json!({
            "query": {
                "pages": [
                    {
                        "title": "Flower",
                        "langlinks": [{ "title": "ดอกไม้", "lang": "th" }]
                    },
                    {
                        "title": "Petal",
                        "langlinks": [{ "title": "กลีบดอก", "lang": "th" }]
                    }
                ]
            }
        });

        let langlinks = parse_langlinks(&response).unwrap();

        assert_eq!(langlinks.len(), 2);
        assert!(langlinks.iter().any(|link| {
            link.page_title == "Flower" && link.title == "ดอกไม้" && link.lang == "th"
        }));
        assert!(langlinks.iter().any(|link| {
            link.page_title == "Petal" && link.title == "กลีบดอก" && link.lang == "th"
        }));
    }

    #[test]
    fn parse_langlinks_skips_pages_without_langlinks() {
        let response = json!({
            "query": {
                "pages": [
                    { "title": "Flower" },
                    {
                        "title": "Petal",
                        "langlinks": [{ "title": "กลีบดอก", "lang": "th" }]
                    }
                ]
            }
        });

        let langlinks = parse_langlinks(&response).unwrap();

        assert_eq!(langlinks.len(), 1);
        assert_eq!(langlinks[0].page_title, "Petal");
        assert_eq!(langlinks[0].title, "กลีบดอก");
        assert_eq!(langlinks[0].lang, "th");
    }

    #[tokio::test]
    async fn fetch_langlinks_for_language_uses_the_requested_language() {
        let client = wikipedia_client("en").await.unwrap();
        let fetcher = RawFetcher::new(client);

        let langlinks = fetcher
            .fetch_langlinks_for_language(&["English language"], "fr")
            .await
            .unwrap();

        assert!(langlinks
            .iter()
            .any(|link| { link.page_title == "English language" && link.lang == "fr" }));
    }

    #[test]
    fn parse_resolved_titles_follows_redirects_to_the_canonical_title() {
        let response = json!({
            "query": {
                "redirects": [{ "from": "Hello world", "to": "Hello, world" }],
                "pages": [{ "title": "Hello, world" }]
            }
        });

        assert_eq!(
            parse_resolved_titles(&response, &["Hello world"]).unwrap(),
            vec![ResolvedTitle {
                requested_title: "Hello world".to_string(),
                title: "Hello, world".to_string(),
                missing: false,
            }]
        );
    }

    #[test]
    fn parse_resolved_titles_marks_missing_pages() {
        let response = json!({
            "query": {
                "pages": [{ "title": "No such page", "missing": "" }]
            }
        });

        assert_eq!(
            parse_resolved_titles(&response, &["No such page"]).unwrap(),
            vec![ResolvedTitle {
                requested_title: "No such page".to_string(),
                title: "No such page".to_string(),
                missing: true,
            }]
        );
    }

    #[test]
    fn build_resolved_translated_titles_prefers_thai_of_the_redirected_page() {
        // "Hello world" has no Thai langlink of its own; it redirects to
        // "Hello, world", which does.
        let resolved = vec![ResolvedTitle {
            requested_title: "Hello world".to_string(),
            title: "Hello, world".to_string(),
            missing: false,
        }];
        let langlinks = vec![LangLink {
            page_title: "Hello, world".to_string(),
            title: "สวัสดีโลก".to_string(),
            lang: "th".to_string(),
        }];

        let translated_titles =
            build_resolved_translated_titles(&["Hello world"], &resolved, &langlinks);

        assert_eq!(
            translated_titles.get("Hello world").map(String::as_str),
            Some("สวัสดีโลก")
        );
    }

    #[test]
    fn build_resolved_translated_titles_falls_back_to_the_canonical_title_without_thai() {
        let resolved = vec![ResolvedTitle {
            requested_title: "Hello world".to_string(),
            title: "Hello, world".to_string(),
            missing: false,
        }];

        let translated_titles = build_resolved_translated_titles(&["Hello world"], &resolved, &[]);

        assert_eq!(
            translated_titles.get("Hello world").map(String::as_str),
            Some("Hello, world")
        );
    }

    #[tokio::test]
    async fn fetch_wikitext_follows_redirects() {
        let client = wikipedia_client("en").await.unwrap();
        let fetcher = RawFetcher::new(client);

        let redirected_wikitext = fetcher.fetch_wikitext("Hello world").await.unwrap();
        let canonical_wikitext = fetcher.fetch_wikitext("Hello, world").await.unwrap();
        assert!(!redirected_wikitext.is_empty());
        assert_eq!(redirected_wikitext, canonical_wikitext);
    }
}

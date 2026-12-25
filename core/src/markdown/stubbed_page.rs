use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::pipelines::{default_pipeline, default_pipeline_with_whitelist, TEMPLATE_WHITELIST};
use super::{pipeline_without_fetcher_with_whitelist, Pipeline, StubData};

/// Fallback value for [`StubbedPage::template_whitelist`] when loading pages
/// saved before the whitelist was stored in the page data. New pages store the
/// exact whitelist they were stubbed with.
fn default_template_whitelist() -> Vec<String> {
    TEMPLATE_WHITELIST
        .iter()
        .map(|pattern| (*pattern).to_string())
        .collect()
}

/// A page whose wikitext has been converted to Markdown-like text with
/// placeholder tokens for templates and references.
#[derive(Debug, Serialize)]
pub struct StubbedPage {
    /// The Markdown-like page text containing template and reference tokens.
    pub stubbed: String,
    /// Data needed to restore the stubbed page, keyed by job, then by token.
    pub stub_data: StubData,
    /// Template name patterns that stay inline instead of being saved.
    pub template_whitelist: Vec<String>,
}

impl<'de> Deserialize<'de> for StubbedPage {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // Also read pages saved with the old separate `template` and
        // `references` maps, turning them into pipeline stub data sections.
        #[derive(Deserialize)]
        struct RawStubbedPage {
            stubbed: String,
            #[serde(default)]
            stub_data: Option<StubData>,
            #[serde(default)]
            config: Option<StubData>,
            #[serde(default)]
            template: HashMap<String, String>,
            #[serde(default)]
            references: HashMap<String, String>,
            #[serde(default = "default_template_whitelist")]
            template_whitelist: Vec<String>,
        }

        let raw = RawStubbedPage::deserialize(deserializer)?;
        let stub_data = raw.stub_data.or(raw.config).unwrap_or_else(|| {
            let mut stub_data = StubData::new();
            if !raw.template.is_empty() {
                stub_data.insert("templates".to_string(), raw.template);
            }
            if !raw.references.is_empty() {
                stub_data.insert("references".to_string(), raw.references);
            }
            stub_data
        });
        Ok(Self {
            stubbed: raw.stubbed,
            stub_data,
            template_whitelist: raw.template_whitelist,
        })
    }
}

impl StubbedPage {
    /// Converts `wikitext` to Markdown using the fallback
    /// [`TEMPLATE_WHITELIST`] and collects the templates and references that
    /// were replaced with tokens. The web UI uses
    /// [`Self::from_wikitext_with_whitelist`] with its editable list instead.
    pub async fn from_wikitext(wikitext: &str) -> Self {
        let pipeline = default_pipeline()
            .await
            .unwrap_or_else(|_| pipeline_without_fetcher_with_whitelist(TEMPLATE_WHITELIST));
        Self::from_wikitext_with_pipeline(wikitext, TEMPLATE_WHITELIST, &pipeline).await
    }

    /// Converts `wikitext` to Markdown using a custom template whitelist and
    /// collects the templates and references that were replaced with tokens.
    pub async fn from_wikitext_with_whitelist(wikitext: &str, whitelist: &[&str]) -> Self {
        let pipeline = default_pipeline_with_whitelist(whitelist)
            .await
            .unwrap_or_else(|_| pipeline_without_fetcher_with_whitelist(whitelist));
        Self::from_wikitext_with_pipeline(wikitext, whitelist, &pipeline).await
    }

    /// Converts `wikitext` using the provided pipeline.
    pub(crate) async fn from_wikitext_with_pipeline(
        wikitext: &str,
        whitelist: &[&str],
        pipeline: &Pipeline,
    ) -> Self {
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        Self {
            stubbed,
            stub_data,
            template_whitelist: whitelist
                .iter()
                .map(|pattern| (*pattern).to_string())
                .collect(),
        }
    }

    /// Serializes this page and all stubbing metadata as JSON.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }

    /// Restores a page and its stubbing metadata from JSON.
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|error| error.to_string())
    }

    /// Restores the stubbed Markdown-like text to MediaWiki wikitext.
    pub fn restub(&self) -> String {
        let whitelist: Vec<&str> = self.template_whitelist.iter().map(String::as_str).collect();
        pipeline_without_fetcher_with_whitelist(&whitelist).restub(&self.stubbed, &self.stub_data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    async fn stub_without_fetcher(wikitext: &str, whitelist: &[&str]) -> StubbedPage {
        let pipeline = pipeline_without_fetcher_with_whitelist(whitelist);
        StubbedPage::from_wikitext_with_pipeline(wikitext, whitelist, &pipeline).await
    }

    #[tokio::test]
    async fn from_wikitext_returns_markdown_and_tokens() {
        let wikitext = "{{Box|name=Example}}\n== Title ==\n[[Missing target page|Label]] <ref name=\"source\">Citation</ref>";
        let page = stub_without_fetcher(wikitext, TEMPLATE_WHITELIST).await;

        assert!(page.stubbed.contains("<template-s name=\"Box#1\"/>"));
        assert!(page.stubbed.contains("## Title"));
        assert!(page.stubbed.contains("[Label](<Missing target page>)"));
        assert!(page.stubbed.contains("[^source]"));
        assert_eq!(
            page.stub_data
                .get("templates")
                .and_then(|data| data.get("Box#1"))
                .map(String::as_str),
            Some("Box|name=Example")
        );
        assert_eq!(
            page.stub_data
                .get("references")
                .and_then(|data| data.get("source"))
                .map(String::as_str),
            Some("Citation")
        );
    }

    #[tokio::test]
    async fn from_wikitext_keeps_angle_bracket_links_readable() {
        let wikitext = "[[โดเมน (ชีววิทยา)|โดเมน]] and A & B";
        let page = stub_without_fetcher(wikitext, TEMPLATE_WHITELIST).await;

        assert!(page.stubbed.contains("[โดเมน](<โดเมน (ชีววิทยา)>)"));
        assert!(!page.stubbed.contains("&lt;"));
        assert!(!page.stubbed.contains("&gt;"));
        assert_eq!(page.restub(), wikitext);
    }

    #[tokio::test]
    async fn custom_whitelist_keeps_matching_templates_inline_and_round_trips() {
        let wikitext = "{{Custom|name=Example}} {{Other|name=Saved}}";
        let page = stub_without_fetcher(wikitext, &["custom"]).await;

        assert!(page.stubbed.contains("<Custom name=\"Example\"/>"));
        assert!(page.stubbed.contains("<template-s name=\"Other#1\"/>"));
        assert_eq!(page.template_whitelist, vec!["custom".to_string()]);
        assert_eq!(page.restub(), wikitext);
    }

    #[tokio::test]
    async fn from_wikitext_keeps_angle_bracket_links_readable_inside_template_params() {
        let wikitext = "{{small|[[abc (link)]]}}";
        let page = stub_without_fetcher(wikitext, TEMPLATE_WHITELIST).await;

        assert!(page
            .stubbed
            .contains("<small p1=\"[abc (link)](<abc (link)>)\"/>"));
        assert!(!page.stubbed.contains("&lt;"));
        assert!(!page.stubbed.contains("&gt;"));
        assert_eq!(page.restub(), wikitext);
    }

    #[test]
    fn to_json_serializes_the_page_and_metadata() {
        let page = StubbedPage {
            stubbed: "[ABC](ABCTranslated) [^source] <template-s name=\"Infobox#1\"/>".to_string(),
            stub_data: HashMap::from([
                (
                    "templates".to_string(),
                    HashMap::from([("Infobox#1".to_string(), "Infobox|name=Example".to_string())]),
                ),
                (
                    "references".to_string(),
                    HashMap::from([("source".to_string(), "Citation".to_string())]),
                ),
            ]),
            template_whitelist: vec!["small".to_string()],
        };

        let serialized = page.to_json().unwrap();
        let value: serde_json::Value = serde_json::from_str(&serialized).unwrap();

        assert_eq!(value.as_object().unwrap().len(), 3);
        assert_eq!(
            value["stub_data"]["templates"]["Infobox#1"],
            "Infobox|name=Example"
        );
        assert_eq!(value["stub_data"]["references"]["source"], "Citation");
        assert_eq!(value["template_whitelist"][0], "small");
    }

    #[test]
    fn from_json_restores_the_page_and_metadata() {
        let page = StubbedPage {
            stubbed: "[ABC](ABCTranslated) [^source] <template-s name=\"Infobox#1\"/>".to_string(),
            stub_data: HashMap::from([
                (
                    "templates".to_string(),
                    HashMap::from([("Infobox#1".to_string(), "Infobox|name=Example".to_string())]),
                ),
                (
                    "references".to_string(),
                    HashMap::from([("source".to_string(), "Citation".to_string())]),
                ),
            ]),
            template_whitelist: vec!["small".to_string()],
        };

        let restored = StubbedPage::from_json(&page.to_json().unwrap()).unwrap();

        assert_eq!(restored.stubbed, page.stubbed);
        assert_eq!(restored.stub_data, page.stub_data);
        assert_eq!(restored.template_whitelist, page.template_whitelist);
        assert_eq!(restored.restub(), page.restub());
    }

    #[test]
    fn from_json_reads_legacy_template_and_reference_fields() {
        let json = r#"{
            "stubbed": "[ABC](ABCTranslated) [^source] <template-s name=\"Infobox#1\"/>",
            "template": {"Infobox#1": "Infobox|name=Example"},
            "references": {"source": "Citation"},
            "template_whitelist": []
        }"#;
        let page = StubbedPage::from_json(json).unwrap();

        assert_eq!(
            page.stub_data
                .get("templates")
                .and_then(|data| data.get("Infobox#1"))
                .map(String::as_str),
            Some("Infobox|name=Example")
        );
        assert_eq!(
            page.stub_data
                .get("references")
                .and_then(|data| data.get("source"))
                .map(String::as_str),
            Some("Citation")
        );
        assert_eq!(
            page.restub(),
            "[[ABCTranslated|ABC]] <ref name=\"source\">Citation</ref> {{Infobox|name=Example}}"
        );
    }

    #[test]
    fn restub_restores_links_references_and_templates() {
        let page = StubbedPage {
            stubbed: "[ABC](ABCTranslated) [^source] [^2] <template-s name=\"Infobox#1\"/>"
                .to_string(),
            stub_data: HashMap::from([
                (
                    "templates".to_string(),
                    HashMap::from([("Infobox#1".to_string(), "Infobox|name=Example".to_string())]),
                ),
                (
                    "references".to_string(),
                    HashMap::from([
                        ("source".to_string(), "Citation".to_string()),
                        ("2".to_string(), "Unnamed citation".to_string()),
                    ]),
                ),
            ]),
            template_whitelist: Vec::new(),
        };

        assert_eq!(
            page.restub(),
            "[[ABCTranslated|ABC]] <ref name=\"source\">Citation</ref> <ref>Unnamed citation</ref> {{Infobox|name=Example}}"
        );
    }

    #[test]
    fn restub_restores_a_parenthesized_thai_markdown_target() {
        let page = StubbedPage {
            stubbed: "[โดเมน](<โดเมน (ชีววิทยา)>)".to_string(),
            stub_data: HashMap::new(),
            template_whitelist: Vec::new(),
        };

        assert_eq!(page.restub(), "[[โดเมน (ชีววิทยา)|โดเมน]]");
    }

    #[test]
    fn restub_restores_repeated_named_references_with_one_definition() {
        let page = StubbedPage {
            stubbed: "[^source] and [^source]".to_string(),
            stub_data: HashMap::from([(
                "references".to_string(),
                HashMap::from([("source".to_string(), "Citation".to_string())]),
            )]),
            template_whitelist: Vec::new(),
        };

        assert_eq!(
            page.restub(),
            "<ref name=\"source\">Citation</ref> and <ref name=\"source\" />"
        );
    }
}

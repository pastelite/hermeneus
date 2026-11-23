use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::restub::{restub_links, restub_references, restub_title};
use super::stub::{stub_links, stub_ref, stub_title, TEMPLATE_WHITELIST};
use super::template_new::{restub_template_with_whitelist_xml, stub_template_with_whitelist_xml};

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
#[derive(Debug, Serialize, Deserialize)]
pub struct StubbedPage {
    /// The Markdown-like page text containing template and reference tokens.
    pub stubbed: String,
    /// Saved templates keyed by their `name#n` token.
    pub template: HashMap<String, String>,
    /// Saved references keyed by their footnote label.
    pub references: HashMap<String, String>,
    /// Template name patterns that stay inline instead of being saved.
    #[serde(default = "default_template_whitelist")]
    pub template_whitelist: Vec<String>,
}

impl StubbedPage {
    /// Converts `wikitext` to Markdown using the fallback
    /// [`TEMPLATE_WHITELIST`] and collects the templates and references that
    /// were replaced with tokens. The web UI uses
    /// [`Self::from_wikitext_with_whitelist`] with its editable list instead.
    pub fn from_wikitext(wikitext: &str) -> Self {
        Self::from_wikitext_with_whitelist(wikitext, TEMPLATE_WHITELIST)
    }

    /// Converts `wikitext` to Markdown using a custom template whitelist and
    /// collects the templates and references that were replaced with tokens.
    pub fn from_wikitext_with_whitelist(wikitext: &str, whitelist: &[&str]) -> Self {
        // Refs and links are stubbed before templates so their placeholder
        // tokens end up inside the template XML (and get restored again after
        // the templates do). Links like `[label](<Target (disambiguation)>)`
        // already exist before the template step, and top-level text is left
        // unescaped so the AI sees readable markdown.
        let (reference_wikitext, references) = stub_ref(wikitext);
        let link_wikitext = stub_links(&reference_wikitext);
        let title_wikitext = stub_title(&link_wikitext);
        let (stubbed, template) = stub_template_with_whitelist_xml(&title_wikitext, whitelist);

        Self {
            stubbed,
            template,
            references,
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
        // Do the templates first. Restoring refs and links afterwards turns
        // their placeholder tokens back into wikitext. Top-level text was not
        // escaped, so restub also puts stray `<...>` from markdown links back
        // exactly as it found them. Use the whitelist that was active when the
        // page was stubbed so inline templates are restored consistently.
        let whitelist: Vec<&str> = self
            .template_whitelist
            .iter()
            .map(String::as_str)
            .collect();
        let wikitext =
            restub_template_with_whitelist_xml(&self.stubbed, &self.template, &whitelist);
        let wikitext = restub_references(&wikitext, &self.references);
        let wikitext = restub_links(&wikitext);
        restub_title(&wikitext)
    }
}

impl From<&str> for StubbedPage {
    fn from(wikitext: &str) -> Self {
        Self::from_wikitext(wikitext)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn from_wikitext_returns_markdown_and_tokens() {
        let wikitext = "{{Box|name=Example}}\n== Title ==\n[[Target|Label]] <ref name=\"source\">Citation</ref>";
        let page = StubbedPage::from(wikitext);

        assert!(page.stubbed.contains("<template-s name=\"Box#1\"/>"));
        assert!(page.stubbed.contains("## Title"));
        assert!(page.stubbed.contains("[Label](Target)"));
        assert!(page.stubbed.contains("[^source]"));
        assert_eq!(
            page.template.get("Box#1").map(String::as_str),
            Some("Box|name=Example")
        );
        assert_eq!(
            page.references.get("source").map(String::as_str),
            Some("Citation")
        );
    }

    #[test]
    fn from_wikitext_keeps_angle_bracket_links_readable() {
        let wikitext = "[[โดเมน (ชีววิทยา)|โดเมน]] and A & B";
        let page = StubbedPage::from(wikitext);

        assert!(page.stubbed.contains("[โดเมน](<โดเมน (ชีววิทยา)>)"));
        assert!(!page.stubbed.contains("&lt;"));
        assert!(!page.stubbed.contains("&gt;"));
        assert_eq!(page.restub(), wikitext);
    }

    #[test]
    fn custom_whitelist_keeps_matching_templates_inline_and_round_trips() {
        let wikitext = "{{Custom|name=Example}} {{Other|name=Saved}}";
        let page = StubbedPage::from_wikitext_with_whitelist(wikitext, &["custom"]);

        assert!(page.stubbed.contains("<Custom name=\"Example\"/>"));
        assert!(page.stubbed.contains("<template-s name=\"Other#1\"/>"));
        assert_eq!(page.template_whitelist, vec!["custom".to_string()]);
        assert_eq!(page.restub(), wikitext);
    }

    #[test]
    fn from_wikitext_keeps_angle_bracket_links_readable_inside_template_params() {
        let wikitext = "{{small|[[abc (link)]]}}";
        let page = StubbedPage::from(wikitext);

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
            template: HashMap::from([(
                "Infobox#1".to_string(),
                "Infobox|name=Example".to_string(),
            )]),
            references: HashMap::from([("source".to_string(), "Citation".to_string())]),
            template_whitelist: vec!["small".to_string()],
        };

        let serialized = page.to_json().unwrap();
        let value: serde_json::Value = serde_json::from_str(&serialized).unwrap();

        assert_eq!(value.as_object().unwrap().len(), 4);
        assert_eq!(value["template"]["Infobox#1"], "Infobox|name=Example");
        assert_eq!(value["references"]["source"], "Citation");
        assert_eq!(value["template_whitelist"][0], "small");
    }

    #[test]
    fn from_json_restores_the_page_and_metadata() {
        let page = StubbedPage {
            stubbed: "[ABC](ABCTranslated) [^source] <template-s name=\"Infobox#1\"/>".to_string(),
            template: HashMap::from([(
                "Infobox#1".to_string(),
                "Infobox|name=Example".to_string(),
            )]),
            references: HashMap::from([("source".to_string(), "Citation".to_string())]),
            template_whitelist: vec!["small".to_string()],
        };

        let restored = StubbedPage::from_json(&page.to_json().unwrap()).unwrap();

        assert_eq!(restored.stubbed, page.stubbed);
        assert_eq!(restored.template, page.template);
        assert_eq!(restored.references, page.references);
        assert_eq!(restored.template_whitelist, page.template_whitelist);
        assert_eq!(restored.restub(), page.restub());
    }

    #[test]
    fn restub_restores_links_references_and_templates() {
        let page = StubbedPage {
            stubbed: "[ABC](ABCTranslated) [^source] [^2] <template-s name=\"Infobox#1\"/>"
                .to_string(),
            template: HashMap::from([(
                "Infobox#1".to_string(),
                "Infobox|name=Example".to_string(),
            )]),
            references: HashMap::from([
                ("source".to_string(), "Citation".to_string()),
                ("2".to_string(), "Unnamed citation".to_string()),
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
            template: HashMap::new(),
            references: HashMap::new(),
            template_whitelist: Vec::new(),
        };

        assert_eq!(page.restub(), "[[โดเมน (ชีววิทยา)|โดเมน]]");
    }

    #[test]
    fn restub_restores_repeated_named_references_with_one_definition() {
        let page = StubbedPage {
            stubbed: "[^source] and [^source]".to_string(),
            template: HashMap::new(),
            references: HashMap::from([("source".to_string(), "Citation".to_string())]),
            template_whitelist: Vec::new(),
        };

        assert_eq!(
            page.restub(),
            "<ref name=\"source\">Citation</ref> and <ref name=\"source\" />"
        );
    }
}

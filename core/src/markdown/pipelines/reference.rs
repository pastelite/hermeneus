use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::OnceLock,
};

use super::PipelineJob;

/// Replaces `<ref>` tags with footnote markers and restores them.
pub struct ReferencePipelineJob;

impl ReferencePipelineJob {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ReferencePipelineJob {
    fn default() -> Self {
        Self::new()
    }
}

impl PipelineJob for ReferencePipelineJob {
    fn data_key(&self) -> &'static str {
        "references"
    }

    fn stub<'a>(
        &'a self,
        input: &'a str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = (String, HashMap<String, String>)> + 'a>,
    > {
        Box::pin(async move { stub_ref(input) })
    }

    fn restub(&self, input: &str, map: &HashMap<String, String>) -> String {
        restub_references(input, map)
    }
}

/// Replaces `<ref>` tags in `wikitext` with Markdown footnote markers.
///
/// A named ref such as `<ref name="source">Citation</ref>` reuses the same key
/// every time it appears, and a self-closing named ref inherits the body from a
/// later definition. Unnamed refs are numbered in order of appearance. Returns
/// the rewritten text and a map from footnote key to citation body.
fn stub_ref(wikitext: &str) -> (String, HashMap<String, String>) {
    // Matches paired refs like `<ref>citation</ref>` and self-closing refs
    // like `<ref name="source" />`. It captures the opening-tag attributes
    // and, when present, the body between the tags.
    static REF_TAG: OnceLock<Regex> = OnceLock::new();

    // Finds the `name` attribute in forms like `name="source"`,
    // `name='source'`, or `name=source`. Capture groups 1, 2, and 3 contain
    // the value for those respective forms.
    static REF_NAME: OnceLock<Regex> = OnceLock::new();

    let ref_tag = REF_TAG.get_or_init(|| {
        Regex::new(r"(?is)<ref\b(?P<attrs>[^>]*?)(?:/\s*>|>(?P<body>.*?)</ref\s*>)")
            .expect("ref tag regex is valid")
    });
    let ref_name = REF_NAME.get_or_init(|| {
        Regex::new(r#"(?i)(?:^|\s)name\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s/>]+))"#)
            .expect("ref name regex is valid")
    });

    let mut references = HashMap::new();
    let mut replacements = Vec::new();

    for captures in ref_tag.captures_iter(wikitext) {
        let whole_ref = captures.get(0).expect("whole ref match exists");
        let attrs = captures
            .name("attrs")
            .map_or("", |capture| capture.as_str());
        let body = captures.name("body").map_or("", |capture| capture.as_str());

        let key = if let Some(name) = ref_name
            .captures(attrs)
            .and_then(|captures| {
                captures
                    .get(1)
                    .or_else(|| captures.get(2))
                    .or_else(|| captures.get(3))
            })
            .map(|capture| capture.as_str())
            .filter(|name| !name.is_empty())
        {
            let value = references
                .entry(name.to_string())
                .or_insert_with(String::new);
            // A self-closing named ref may appear before its definition.
            if value.is_empty() && !body.is_empty() {
                value.push_str(body);
            }
            name.to_string()
        } else {
            let mut number = references.len() + 1;
            while references.contains_key(&number.to_string()) {
                number += 1;
            }
            let key = number.to_string();
            references.insert(key.clone(), body.to_string());
            key
        };

        replacements.push((whole_ref.start()..whole_ref.end(), format!("[^{key}]")));
    }

    let mut output = wikitext.to_string();
    for (range, replacement) in replacements.into_iter().rev() {
        output.replace_range(range, &replacement);
    }

    (output, references)
}

/// Replaces `[^key]` markers in `text` with MediaWiki `<ref>` tags.
///
/// Digit-only keys become unnamed refs. Named refs use one full definition and
/// self-closing tags for later uses, and an empty saved body produces a
/// self-closing ref. Markers without a saved value are left untouched.
fn restub_references(wikitext: &str, references: &HashMap<String, String>) -> String {
    static REFERENCE: OnceLock<Regex> = OnceLock::new();
    let reference = REFERENCE
        .get_or_init(|| Regex::new(r"\[\^(?P<key>[^\]]+)\]").expect("reference regex is valid"));

    let mut seen_named_references = HashSet::new();
    let mut replacements = Vec::new();

    for captures in reference.captures_iter(wikitext) {
        let whole_reference = captures.get(0).expect("whole reference match exists");
        let key = captures
            .name("key")
            .expect("reference key match exists")
            .as_str();
        let Some(value) = references.get(key) else {
            continue;
        };

        let restored = if key.chars().all(|character| character.is_ascii_digit()) {
            format!("<ref>{value}</ref>")
        } else if seen_named_references.insert(key) {
            if value.is_empty() {
                format!("<ref name=\"{key}\" />")
            } else {
                format!("<ref name=\"{key}\">{value}</ref>")
            }
        } else {
            format!("<ref name=\"{key}\" />")
        };

        replacements.push((whole_reference.start()..whole_reference.end(), restored));
    }

    apply_replacements(wikitext.to_string(), replacements)
}

/// Applies `replacements` from the end of `text` so earlier byte ranges remain
/// valid as the string is rewritten.
fn apply_replacements(mut text: String, replacements: Vec<(Range<usize>, String)>) -> String {
    for (range, replacement) in replacements.into_iter().rev() {
        text.replace_range(range, &replacement);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_ref_reuses_named_refs_and_numbers_unnamed_refs() {
        let (output, references) = stub_ref(
            "Before <ref name=\"source\">Citation</ref>, after <ref name='source' /> and <ref>Another citation</ref>.",
        );

        assert_eq!(output, "Before [^source], after [^source] and [^2].");
        assert_eq!(
            references.get("source").map(String::as_str),
            Some("Citation")
        );
        assert_eq!(
            references.get("2").map(String::as_str),
            Some("Another citation")
        );
    }

    #[test]
    fn stub_ref_fills_forward_named_reference_definition() {
        let (output, references) =
            stub_ref("First <ref name=\"source\" /> then <ref name=\"source\">Citation</ref>.");

        assert_eq!(output, "First [^source] then [^source].");
        assert_eq!(
            references.get("source").map(String::as_str),
            Some("Citation")
        );
    }

    #[test]
    fn restub_references_restores_numbered_and_named_refs() {
        let references = HashMap::from([
            ("source".to_string(), "Citation".to_string()),
            ("2".to_string(), "Unnamed citation".to_string()),
            ("empty".to_string(), String::new()),
        ]);

        assert_eq!(
            restub_references(
                "[^source] [^source] [^2] [^empty] [^missing]",
                &references
            ),
            "<ref name=\"source\">Citation</ref> <ref name=\"source\" /> <ref>Unnamed citation</ref> <ref name=\"empty\" /> [^missing]"
        );
    }

    #[tokio::test]
    async fn job_round_trips_references() {
        let job = ReferencePipelineJob::new();
        let wikitext =
            "First <ref name=\"source\">Citation</ref> then <ref name=\"source\" /> and <ref>Another citation</ref>.";
        let (stubbed, data) = job.stub(wikitext).await;

        assert_eq!(stubbed, "First [^source] then [^source] and [^2].");
        assert_eq!(data.len(), 2);
        assert_eq!(job.restub(&stubbed, &data), wikitext);
    }
}

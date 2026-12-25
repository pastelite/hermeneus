use regex::Regex;
use std::{collections::HashMap, sync::OnceLock};

use super::PipelineJob;

/// Converts MediaWiki section headings to Markdown headings and back.
pub struct TitlePipelineJob;

impl TitlePipelineJob {
    pub fn new() -> Self {
        Self
    }
}

impl Default for TitlePipelineJob {
    fn default() -> Self {
        Self::new()
    }
}

impl PipelineJob for TitlePipelineJob {
    fn data_key(&self) -> &'static str {
        "titles"
    }

    fn stub<'a>(
        &'a self,
        input: &'a str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = (String, HashMap<String, String>)> + 'a>,
    > {
        Box::pin(async move { (stub_title(input), HashMap::new()) })
    }

    fn restub(&self, input: &str, _map: &HashMap<String, String>) -> String {
        restub_title(input)
    }
}

/// Converts MediaWiki section headings in `wikitext` to Markdown headings.
///
/// Each pair of `=` markers becomes one `#`, so `== Heading ==` becomes
/// `## Heading`. Headings whose opening and closing marker counts differ are
/// left unchanged.
fn stub_title(wikitext: &str) -> String {
    static TITLE: OnceLock<Regex> = OnceLock::new();
    let title = TITLE.get_or_init(|| {
        Regex::new(r"(?m)^(?P<open>={2,})[ \t]*(?P<title>.*?)[ \t]*(?P<close>={2,})[ \t]*$")
            .expect("title regex is valid")
    });

    title
        .replace_all(wikitext, |captures: &regex::Captures<'_>| {
            let open = captures
                .name("open")
                .expect("opening markers exist")
                .as_str();
            let close = captures
                .name("close")
                .expect("closing markers exist")
                .as_str();
            if open.len() != close.len() {
                return captures
                    .get(0)
                    .expect("whole heading exists")
                    .as_str()
                    .to_string();
            }

            let heading = captures
                .name("title")
                .expect("heading text exists")
                .as_str();
            format!("{} {}", "#".repeat(open.len()), heading.trim())
        })
        .into_owned()
}

/// Converts Markdown headings in `text` back to MediaWiki section headings.
///
/// Two or more leading `#` markers become the same number of `=` markers on
/// both sides, so `## Heading` becomes `== Heading ==`.
fn restub_title(text: &str) -> String {
    static TITLE: OnceLock<Regex> = OnceLock::new();
    let title = TITLE.get_or_init(|| {
        Regex::new(r"(?m)^(?P<marks>#{2,})[ \t]*(?P<title>.*?)$").expect("title regex is valid")
    });

    title
        .replace_all(text, |captures: &regex::Captures<'_>| {
            let marks = captures
                .name("marks")
                .expect("heading markers exist")
                .as_str();
            let heading = captures
                .name("title")
                .expect("heading text exists")
                .as_str();
            let equals = "=".repeat(marks.len());
            format!("{equals} {} {equals}", heading.trim())
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_title_converts_wikitext_heading_levels_to_markdown() {
        assert_eq!(
            stub_title("==test==\n=== abc ===\n==== def ====\n===== ghi =====\n====== jkl ======"),
            "## test\n### abc\n#### def\n##### ghi\n###### jkl"
        );
        assert_eq!(stub_title("== mismatched ==="), "== mismatched ===");
    }

    #[test]
    fn restub_title_converts_markdown_headings_to_wikitext() {
        assert_eq!(
            restub_title("Before\n##test\n### abc\n#### def\n##### ghi\n###### jkl\nAfter"),
            "Before\n== test ==\n=== abc ===\n==== def ====\n===== ghi =====\n====== jkl ======\nAfter"
        );
    }

    #[tokio::test]
    async fn job_round_trips_titles() {
        let job = TitlePipelineJob::new();
        let wikitext = "Before\n== test ==\n=== abc ===\n==== def ====\nAfter";
        let (stubbed, data) = job.stub(wikitext).await;

        assert_eq!(stubbed, "Before\n## test\n### abc\n#### def\nAfter");
        assert!(data.is_empty());
        assert_eq!(job.restub(&stubbed, &data), wikitext);
    }
}

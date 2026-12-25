use regex::Regex;
use std::{collections::HashMap, ops::Range, sync::OnceLock};

use crate::wiki::RawFetcher;

use super::PipelineJob;

/// Namespaces whose links stay as wikitext instead of becoming Markdown
/// links: their pipe-delimited fields are display options/captions, not a
/// page-link label.
const PRESERVED_NAMESPACES: &[&str] = &["file", "image", "category"];

/// Converts wikilinks to Markdown links and back.
///
/// Stubbing converts `[[target|label]]` to `[label](target)` (and `[[target]]`
/// to `[target](target)`), wrapping destinations containing spaces,
/// parentheses, angle brackets, or backslashes in angle brackets. Restubbing
/// restores Markdown links to `[[target|label]]` wikilinks, omitting the pipe
/// label when it matches the target. The conversion is lossless, so no data
/// needs to be saved. File, image, and category links are left as wikitext for
/// their own pipeline jobs.
///
/// With `replace_target` enabled (see [`LinkPipelineJob::with_replace_target`]),
/// stubbing resolves each link target through the fetcher in one batched call
/// and substitutes the result: the Thai title of the redirect-resolved page if
/// one exists, otherwise its canonical English title. A failed fetch keeps the
/// targets as written.
pub struct LinkPipelineJob {
    fetcher: Option<RawFetcher>,
}

impl LinkPipelineJob {
    /// A job that keeps link targets exactly as written.
    pub fn new() -> Self {
        Self { fetcher: None }
    }

    /// A job that replaces link targets with the resolved translated title
    /// fetched from `fetcher`.
    pub fn with_replace_target(fetcher: RawFetcher) -> Self {
        Self {
            fetcher: Some(fetcher),
        }
    }
}

impl Default for LinkPipelineJob {
    fn default() -> Self {
        Self::new()
    }
}

impl PipelineJob for LinkPipelineJob {
    fn data_key(&self) -> &'static str {
        "links"
    }

    fn stub<'a>(
        &'a self,
        input: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = (String, HashMap<String, String>)> + 'a>>
    {
        Box::pin(async move {
            let replacements = match &self.fetcher {
                Some(fetcher) => {
                    let pages = collect_pages(input);
                    fetcher
                        .fetch_resolved_translated_titles(&pages)
                        .await
                        .unwrap_or_default()
                }
                None => HashMap::new(),
            };
            (stub_links(input, &replacements), HashMap::new())
        })
    }

    fn restub(&self, input: &str, _map: &HashMap<String, String>) -> String {
        restub_links(input)
    }
}

/// Returns the page part of a link target, without any `#section` fragment.
fn page_part(target: &str) -> &str {
    target.split_once('#').map_or(target, |(page, _)| page)
}

/// Collects the unique page titles linked from `input`, skipping preserved
/// namespaces and ignoring duplicate targets and `#section` fragments.
fn collect_pages(input: &str) -> Vec<&str> {
    let mut pages = Vec::new();
    for captures in wikilink_regex().captures_iter(input) {
        let target = captures
            .name("target")
            .expect("link target match exists")
            .as_str()
            .trim();
        if is_preserved_namespace(target) {
            continue;
        }
        let page = page_part(target);
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    pages
}

fn is_preserved_namespace(target: &str) -> bool {
    target.split_once(':').is_some_and(|(namespace, _)| {
        PRESERVED_NAMESPACES
            .iter()
            .any(|preserved| namespace.eq_ignore_ascii_case(preserved))
    })
}

/// Converts `[[target|label]]` wikilinks in `wikitext` to Markdown links.
///
/// File, image, and category links are left as wikitext for their own jobs, and
/// destinations containing spaces, parentheses, angle brackets, or backslashes
/// are wrapped
/// in angle brackets. Any target with an entry in `replacements` has its
/// destination swapped for the resolved title, keeping its `#section` fragment.
fn stub_links(wikitext: &str, replacements: &HashMap<String, String>) -> String {
    let link = wikilink_regex();

    let mut replacements_out = Vec::new();

    for captures in link.captures_iter(wikitext) {
        let whole_link = captures.get(0).expect("whole link match exists");
        let target = captures
            .name("target")
            .expect("link target match exists")
            .as_str()
            .trim();

        // File links use their pipe-delimited fields for display options and
        // captions (for example `[[File:photo.jpg|thumb|Caption]]`), not as a
        // normal link label. Preserve the original wikitext so those fields
        // are never mistaken for a page-link label.
        if is_preserved_namespace(target) {
            continue;
        }

        let label = captures
            .name("label")
            .map_or(target, |capture| capture.as_str().trim());

        replacements_out.push((
            whole_link.start()..whole_link.end(),
            format!(
                "[{label}]({})",
                markdown_link_destination(target, replacements)
            ),
        ));
    }

    apply_replacements(wikitext.to_string(), replacements_out)
}

/// Returns the shared regex that matches `[[target]]` and `[[target|label]]`.
fn wikilink_regex() -> &'static Regex {
    static LINK: OnceLock<Regex> = OnceLock::new();
    LINK.get_or_init(|| {
        Regex::new(r"\[\[(?P<target>[^\[\]|]+)(?:\|(?P<label>[^\[\]]*))?\]\]")
            .expect("link regex is valid")
    })
}

/// Formats `destination` for a Markdown link, wrapping it in angle brackets
/// when it contains whitespace or characters that would end the link early.
///
/// If `destination`'s page part is in `replacements`, the resolved title is
/// used instead, with any `#section` fragment reattached.
fn markdown_link_destination(destination: &str, replacements: &HashMap<String, String>) -> String {
    let (page, fragment) = match destination.split_once('#') {
        Some((page, fragment)) => (page, Some(fragment)),
        None => (destination, None),
    };
    let resolved = replacements.get(page).map_or(page, String::as_str);
    let destination = match fragment {
        Some(fragment) => format!("{resolved}#{fragment}"),
        None => resolved.to_string(),
    };

    if destination.chars().any(|character| {
        character.is_whitespace() || matches!(character, '(' | ')' | '<' | '>' | '\\')
    }) {
        let escaped = destination
            .replace('\\', "\\\\")
            .replace('<', "\\<")
            .replace('>', "\\>");
        format!("<{escaped}>")
    } else {
        destination
    }
}

/// Restores Markdown links in `text` to `[[target]]` or `[[target|label]]`.
///
/// Angle-bracketed destinations are unescaped first, and the pipe label is
/// omitted when it matches the target.
fn restub_links(wikitext: &str) -> String {
    static LINK: OnceLock<Regex> = OnceLock::new();
    let link = LINK.get_or_init(|| {
        Regex::new(r"\[(?P<label>[^\[\]]*)\]\((?:<(?P<angled>(?:\\.|[^>])*)>|(?P<plain>[^)]*))\)")
            .expect("Markdown link regex is valid")
    });

    let mut replacements = Vec::new();
    for captures in link.captures_iter(wikitext) {
        let whole_link = captures.get(0).expect("whole link match exists");
        let label = captures
            .name("label")
            .expect("link label match exists")
            .as_str();
        let target = captures
            .name("angled")
            .map(|target| unescape_markdown_destination(target.as_str()))
            .or_else(|| {
                captures
                    .name("plain")
                    .map(|target| target.as_str().to_string())
            })
            .expect("link target match exists");
        let restored = if label == target {
            format!("[[{target}]]")
        } else {
            format!("[[{target}|{label}]]")
        };
        replacements.push((whole_link.start()..whole_link.end(), restored));
    }

    apply_replacements(wikitext.to_string(), replacements)
}

/// Removes Markdown backslash escapes before ASCII punctuation in a target.
fn unescape_markdown_destination(destination: &str) -> String {
    let mut characters = destination.chars().peekable();
    let mut output = String::new();

    while let Some(character) = characters.next() {
        if character == '\\'
            && characters
                .peek()
                .is_some_and(|next| next.is_ascii_punctuation())
        {
            output.push(characters.next().expect("peeked character exists"));
        } else {
            output.push(character);
        }
    }

    output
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
    use std::collections::HashMap;

    fn no_replacements() -> HashMap<String, String> {
        HashMap::new()
    }

    #[test]
    fn stub_converts_wikilinks_to_markdown_links() {
        assert_eq!(
            stub_links(
                "[[123|ABC]] [[ABC]] [[Missing|Shown]] [[Plain]]",
                &no_replacements(),
            ),
            "[ABC](123) [ABC](ABC) [Shown](Missing) [Plain](Plain)"
        );
    }

    #[test]
    fn stub_angle_brackets_destinations_with_spaces_or_parentheses() {
        assert_eq!(
            stub_links("[[ABC (link)|Stuff]] [[Some page]]", &no_replacements(),),
            "[Stuff](<ABC (link)>) [Some page](<Some page>)"
        );
    }

    #[test]
    fn stub_preserves_underscored_parenthetical_targets() {
        assert_eq!(
            stub_links("[[Mercury_(planet)|Mercury]]", &no_replacements()),
            "[Mercury](<Mercury_(planet)>)"
        );
        assert_eq!(
            stub_links("[[Mercury_(planet)#History|Mercury]]", &no_replacements(),),
            "[Mercury](<Mercury_(planet)#History>)"
        );
    }

    #[test]
    fn stub_preserves_file_links_and_their_pipe_options() {
        assert_eq!(
            stub_links(
                "[[Image:Soja texturiert.jpg|thumb|Textured soy chunks]] and [[File:other.jpg|alt=Soy|A caption]] and [[Image|the Image article]]",
                &no_replacements(),
            ),
            "[[Image:Soja texturiert.jpg|thumb|Textured soy chunks]] and [[File:other.jpg|alt=Soy|A caption]] and [the Image article](Image)"
        );
    }

    #[test]
    fn wikilink_regex_captures_target_and_optional_label() {
        let captures = wikilink_regex().captures("[[Target|Label]]").unwrap();

        assert_eq!(&captures["target"], "Target");
        assert_eq!(&captures["label"], "Label");
    }

    #[test]
    fn markdown_link_destination_angle_brackets_destinations_when_needed() {
        assert_eq!(
            markdown_link_destination("Plain", &no_replacements()),
            "Plain"
        );
        assert_eq!(
            markdown_link_destination("ABC (link)", &no_replacements()),
            "<ABC (link)>"
        );
        assert_eq!(
            markdown_link_destination(r"a\b", &no_replacements()),
            r"<a\\b>"
        );
    }

    #[test]
    fn markdown_link_destination_uses_replacement_and_keeps_fragment() {
        let mut replacements = HashMap::new();
        replacements.insert("Hello world".to_string(), "สวัสดีโลก".to_string());

        assert_eq!(
            markdown_link_destination("Hello world#History", &replacements),
            "สวัสดีโลก#History"
        );
    }

    #[test]
    fn restub_restores_markdown_links() {
        assert_eq!(
            restub_links("[ABC](ABCTranslated) [Plain](Plain) [โดเมน](<โดเมน (ชีววิทยา)>)"),
            "[[ABCTranslated|ABC]] [[Plain]] [[โดเมน (ชีววิทยา)|โดเมน]]"
        );
    }

    #[test]
    fn unescape_markdown_destination_removes_backslash_escapes() {
        assert_eq!(unescape_markdown_destination(r"a\\b\<c\>"), r"a\b<c>");
    }

    #[tokio::test]
    async fn job_round_trips_wikilinks_through_markdown_links() {
        let job = LinkPipelineJob::new();
        let (stubbed, data) = job.stub("[[Target|Label]] [[Plain]] [[Some page]]").await;
        assert_eq!(
            stubbed,
            "[Label](Target) [Plain](Plain) [Some page](<Some page>)"
        );
        assert!(data.is_empty());
        assert_eq!(
            job.restub(&stubbed, &data),
            "[[Target|Label]] [[Plain]] [[Some page]]"
        );
    }

    #[tokio::test]
    async fn replace_target_off_leaves_a_redirect_target_unchanged() {
        let job = LinkPipelineJob::new();
        let (stubbed, _) = job.stub("[[Hello world|Hello]]").await;
        assert_eq!(stubbed, "[Hello](<Hello world>)");
    }

    /// "Hello world" is an English redirect to "Hello, world", which has a
    /// Thai page. The alias itself has no Thai langlink of its own, so this
    /// only resolves to Thai by following the redirect to the canonical page.
    #[cfg(not(target_arch = "wasm32"))]
    #[tokio::test]
    async fn replace_target_uses_thai_title_of_the_redirected_page() {
        let client = crate::wiki::wikipedia_client("en").await.unwrap();
        let fetcher = RawFetcher::new(client);

        let thai_title = fetcher
            .fetch_langlinks(&["Hello, world"])
            .await
            .unwrap()
            .into_iter()
            .next()
            .expect("canonical page should have a Thai language link")
            .title;

        let job = LinkPipelineJob::with_replace_target(fetcher);
        let (stubbed, _) = job.stub("[[Hello world|Hello]]").await;

        let expected_destination = markdown_link_destination(&thai_title, &no_replacements());
        assert_eq!(stubbed, format!("[Hello]({expected_destination})"));
        assert_ne!(stubbed, "[Hello](<Hello world>)");
        assert!(!stubbed.contains("Hello, world"));
    }
}

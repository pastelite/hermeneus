use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;

use crate::wiki::RawFetcher;

use super::PipelineJob;

/// Converts MediaWiki `[[Category:...]]` links to XML-like `<category>` tags
/// and back.
///
/// Stubbing resolves each category through the English Wikipedia fetcher
/// (following redirects) and uses the Thai category title when one exists,
/// otherwise the canonical English title. The namespace prefix is omitted so
/// the AI sees:
///
/// `<category>วิทยาศาสตร์</category>`
///
/// A sort key / display label becomes a `title` attribute:
///
/// `<category title="linkincategory">วิทยาศาสตร์</category>`
///
/// Restubbing emits `[[Category:name]]` or `[[Category:name|title]]`.
pub struct CategoryPipelineJob {
    fetcher: Option<RawFetcher>,
}

impl CategoryPipelineJob {
    /// A job that keeps category names exactly as written.
    pub fn new() -> Self {
        Self { fetcher: None }
    }

    /// A job that replaces category names with redirect-resolved translated
    /// titles fetched from `fetcher`.
    pub fn with_replace_target(fetcher: RawFetcher) -> Self {
        Self {
            fetcher: Some(fetcher),
        }
    }
}

impl Default for CategoryPipelineJob {
    fn default() -> Self {
        Self::new()
    }
}

impl PipelineJob for CategoryPipelineJob {
    fn data_key(&self) -> &'static str {
        "categories"
    }

    fn stub<'a>(
        &'a self,
        input: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = (String, HashMap<String, String>)> + 'a>>
    {
        Box::pin(async move {
            let targets = collect_category_titles(input);
            let replacements = match &self.fetcher {
                Some(fetcher) if !targets.is_empty() => {
                    let requested: Vec<&str> = targets.iter().map(String::as_str).collect();
                    fetcher
                        .fetch_resolved_translated_titles(&requested)
                        .await
                        .unwrap_or_default()
                }
                _ => HashMap::new(),
            };
            (stub_categories(input, &replacements), HashMap::new())
        })
    }

    fn restub(&self, input: &str, _data: &HashMap<String, String>) -> String {
        restub_categories(input)
    }
}

fn stub_categories(input: &str, replacements: &HashMap<String, String>) -> String {
    let mut output = Vec::new();

    for captures in category_link_regex().captures_iter(input) {
        let whole = captures.get(0).expect("whole category link match exists");
        let target = captures
            .name("name")
            .expect("category name match exists")
            .as_str()
            .trim();
        let lookup_key = format!("Category:{target}");
        let resolved = replacements
            .get(&lookup_key)
            .map_or_else(|| target.to_string(), |value| category_name(value));
        let title = captures.name("title").map(|title| title.as_str());

        output.push((
            whole.start()..whole.end(),
            render_category(&resolved, title),
        ));
    }

    apply_replacements(input.to_string(), output)
}

fn restub_categories(input: &str) -> String {
    let mut output = Vec::new();

    for captures in category_tag_regex().captures_iter(input) {
        let whole = captures.get(0).expect("whole category tag match exists");
        let attrs = parse_attrs(
            captures
                .name("attrs")
                .expect("category tag attrs match exists")
                .as_str(),
        );
        let name = captures
            .name("name")
            .expect("category tag name match exists")
            .as_str()
            .trim();

        let restored = match attrs.get("title") {
            Some(title) => format!("[[Category:{name}|{title}]]"),
            None => format!("[[Category:{name}]]"),
        };
        output.push((whole.start()..whole.end(), restored));
    }

    apply_replacements(input.to_string(), output)
}

fn render_category(name: &str, title: Option<&str>) -> String {
    match title {
        Some(title) => format!(
            "<category title=\"{}\">{}</category>",
            escape_xml_attr(title),
            name
        ),
        None => format!("<category>{name}</category>"),
    }
}

fn collect_category_titles(input: &str) -> Vec<String> {
    let mut titles = Vec::new();
    for captures in category_link_regex().captures_iter(input) {
        let target = captures
            .name("name")
            .expect("category name match exists")
            .as_str()
            .trim();
        let title = format!("Category:{target}");
        if !titles.contains(&title) {
            titles.push(title);
        }
    }
    titles
}

/// Removes the category namespace prefix from an English canonical title or a
/// Thai langlink title.
fn category_name(value: &str) -> String {
    let trimmed = value.trim();
    let Some((prefix, rest)) = trimmed.split_once(':') else {
        return trimmed.to_string();
    };
    if prefix.eq_ignore_ascii_case("category") || prefix == "หมวดหมู่" {
        rest.trim_start().to_string()
    } else {
        trimmed.to_string()
    }
}

fn category_link_regex() -> &'static Regex {
    static CATEGORY_LINK: OnceLock<Regex> = OnceLock::new();
    CATEGORY_LINK.get_or_init(|| {
        Regex::new(r"\[\[\s*(?i:category)\s*:(?P<name>[^\[\]|]+)(?:\|(?P<title>[^\[\]]*))?\]\]")
            .expect("category link regex is valid")
    })
}

fn category_tag_regex() -> &'static Regex {
    static CATEGORY_TAG: OnceLock<Regex> = OnceLock::new();
    CATEGORY_TAG.get_or_init(|| {
        Regex::new(r"(?s)<category(?P<attrs>[^>]*)>(?P<name>.*?)</category>")
            .expect("category tag regex is valid")
    })
}

fn parse_attrs(attrs: &str) -> HashMap<String, String> {
    static ATTR: OnceLock<Regex> = OnceLock::new();
    let attr = ATTR.get_or_init(|| {
        Regex::new(r#"(?P<key>[A-Za-z_:][A-Za-z0-9_:.-]*)\s*=\s*"(?P<value>[^"]*)""#)
            .expect("category attribute regex is valid")
    });

    attr.captures_iter(attrs)
        .map(|captures| {
            (
                captures["key"].to_ascii_lowercase(),
                unescape_xml(&captures["value"]),
            )
        })
        .collect()
}

fn escape_xml_attr(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '"' => escaped.push_str("&quot;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn unescape_xml(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn apply_replacements(mut text: String, replacements: Vec<(Range<usize>, String)>) -> String {
    for (range, replacement) in replacements.into_iter().rev() {
        text.replace_range(range, &replacement);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replacements(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    #[test]
    fn stub_uses_thai_category_name_from_prefixed_langlink() {
        let map = replacements(&[("Category:Science", "หมวดหมู่:วิทยาศาสตร์")]);
        let stubbed = stub_categories("[[Category:Science]]", &map);

        assert_eq!(stubbed, "<category>วิทยาศาสตร์</category>");
        assert_eq!(restub_categories(&stubbed), "[[Category:วิทยาศาสตร์]]");
    }

    #[test]
    fn stub_keeps_english_category_name_when_no_thai_exists() {
        let map = replacements(&[("Category:Abc", "Category:Abc")]);
        let stubbed = stub_categories("[[Category:Abc]]", &map);

        assert_eq!(stubbed, "<category>Abc</category>");
        assert_eq!(restub_categories(&stubbed), "[[Category:Abc]]");
    }

    #[test]
    fn piped_category_becomes_title_attribute() {
        let map = replacements(&[("Category:Science", "หมวดหมู่:วิทยาศาสตร์")]);
        let wikitext = "[[category:Science|linkincategory]]";
        let stubbed = stub_categories(wikitext, &map);

        assert_eq!(
            stubbed,
            "<category title=\"linkincategory\">วิทยาศาสตร์</category>"
        );
        assert_eq!(
            restub_categories(&stubbed),
            "[[Category:วิทยาศาสตร์|linkincategory]]"
        );
    }

    #[test]
    fn piped_english_category_keeps_original_case_when_no_translation() {
        let stubbed = stub_categories("[[category:abc|linkincategory]]", &HashMap::new());

        assert_eq!(stubbed, "<category title=\"linkincategory\">abc</category>");
        assert_eq!(
            restub_categories(&stubbed),
            "[[Category:abc|linkincategory]]"
        );
    }

    #[test]
    fn empty_sort_key_round_trips() {
        let stubbed = stub_categories("[[Category:Abc|]]", &HashMap::new());

        assert_eq!(stubbed, "<category title=\"\">Abc</category>");
        assert_eq!(restub_categories(&stubbed), "[[Category:Abc|]]");
    }

    #[test]
    fn namespace_word_is_case_insensitive() {
        assert_eq!(
            stub_categories("[[CATEGORY:Science]]", &HashMap::new()),
            "<category>Science</category>"
        );
        assert_eq!(
            restub_categories("<category>Science</category>"),
            "[[Category:Science]]"
        );
    }

    #[test]
    fn sort_key_attribute_escapes_xml_and_unescapes_on_restub() {
        let wikitext = "[[Category:Science|A & \"B\" <C>]]";
        let stubbed = stub_categories(wikitext, &HashMap::new());

        assert_eq!(
            stubbed,
            "<category title=\"A &amp; &quot;B&quot; &lt;C&gt;\">Science</category>"
        );
        assert_eq!(restub_categories(&stubbed), wikitext);
    }

    #[test]
    fn leaves_non_category_links_alone() {
        let wikitext = "[[File:Example.jpg|thumb]] [[Image:Example.jpg]] [[Target|Label]] [[Category|article]]";
        let stubbed = stub_categories(wikitext, &HashMap::new());

        assert_eq!(stubbed, wikitext);
        assert_eq!(restub_categories(&stubbed), wikitext);
    }

    #[test]
    fn restub_restores_thai_category_tags() {
        assert_eq!(
            restub_categories(
                "Text <category>วิทยาศาสตร์</category> and <category title=\"sort\">ศิลปะ</category>"
            ),
            "Text [[Category:วิทยาศาสตร์]] and [[Category:ศิลปะ|sort]]"
        );
    }

    #[tokio::test]
    async fn job_round_trips_categories_without_fetcher() {
        let job = CategoryPipelineJob::new();
        let wikitext = "[[Category:Abc]] [[category:Def|linkincategory]]";
        let (stubbed, data) = job.stub(wikitext).await;

        assert_eq!(
            stubbed,
            "<category>Abc</category> <category title=\"linkincategory\">Def</category>"
        );
        assert!(data.is_empty());
        assert_eq!(
            job.restub(&stubbed, &data),
            "[[Category:Abc]] [[Category:Def|linkincategory]]"
        );
    }

    #[test]
    fn collects_unique_full_category_titles_for_fetching() {
        let wikitext = "[[Category:Science]] [[category:Science|sort]] [[Category:Art]]";
        assert_eq!(
            collect_category_titles(wikitext),
            vec!["Category:Science".to_string(), "Category:Art".to_string()]
        );
    }
}

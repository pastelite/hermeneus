use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::PipelineJob;

/// Converts MediaWiki `File:` / `Image:` links to XML-like `<file>` tags and back.
///
/// Stubbing exposes the filename, display options, alt text, and caption to the
/// AI in a readable form:
///
/// `<file name="File:Example.jpg" options="thumb|left" alt="Alt text">Caption</file>`
///
/// Options and the filename stay opaque; only the caption and `alt` value are
/// meant to be translated. `Image:` is accepted as an alias and canonicalized
/// to `File:` on output. The original field layout is saved in the job data so
/// restubbing preserves field order and raw syntax exactly.
pub struct FilePipelineJob;

impl FilePipelineJob {
    pub fn new() -> Self {
        Self
    }
}

impl Default for FilePipelineJob {
    fn default() -> Self {
        Self::new()
    }
}

impl PipelineJob for FilePipelineJob {
    fn data_key(&self) -> &'static str {
        "files"
    }

    fn stub<'a>(
        &'a self,
        input: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = (String, HashMap<String, String>)> + 'a>>
    {
        Box::pin(async move { stub_files(input) })
    }

    fn restub(&self, input: &str, data: &HashMap<String, String>) -> String {
        restub_files(input, data)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FileLayout {
    target: String,
    fields: Vec<FileField>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum FileField {
    Raw(String),
    Alt {
        prefix: String,
        value: String,
        suffix: String,
    },
    Caption {
        raw: String,
        value: String,
    },
}

#[derive(Clone, Copy)]
enum FieldClass {
    Raw,
    Alt,
    CaptionCandidate,
}

fn stub_files(input: &str) -> (String, HashMap<String, String>) {
    let mut replacements = Vec::new();
    let mut data = HashMap::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut index = 0;

    while index < input.len() {
        if input[index..].starts_with("[[") {
            if let Some(end) = find_wikilink_end(input, index) {
                let inner = &input[index + 2..end - 2];
                let mut fields = split_top_level_fields(inner);

                if !fields.is_empty() {
                    if let Some(target) = canonical_file_target(fields.remove(0)) {
                        let (rendered, layout) = render_file_stub(&target, fields);
                        let count = counts.entry(target.clone()).or_insert(0);
                        *count += 1;
                        let key = format!("{}#{}", target, count);
                        if let Ok(layout_json) = serde_json::to_string(&layout) {
                            data.insert(key, layout_json);
                        }
                        replacements.push((index..end, rendered));
                        index = end;
                        continue;
                    }
                }
            }
        }

        let ch = input[index..].chars().next().unwrap();
        index += ch.len_utf8();
    }

    (apply_replacements(input.to_string(), replacements), data)
}

fn restub_files(input: &str, data: &HashMap<String, String>) -> String {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut replacements = Vec::new();

    for captures in file_tag_regex().captures_iter(input) {
        let whole = captures.get(0).expect("whole file tag match exists");
        let attrs = parse_attrs(
            captures
                .name("attrs")
                .expect("file tag attrs match exists")
                .as_str(),
        );
        let name = attrs.get("name").cloned().unwrap_or_default();
        let count = counts.entry(name.clone()).or_insert(0);
        *count += 1;
        let key = format!("{}#{}", name, count);
        let caption = captures
            .name("caption")
            .map(|caption| unescape_xml(caption.as_str()));

        let restored = data
            .get(&key)
            .and_then(|layout| serde_json::from_str::<FileLayout>(layout).ok())
            .map_or_else(
                || restore_fallback(&attrs, caption.as_deref()),
                |layout| restore_layout(&attrs, caption.as_deref(), &layout),
            );

        replacements.push((whole.start()..whole.end(), restored));
    }

    apply_replacements(input.to_string(), replacements)
}

fn render_file_stub(target: &str, raw_fields: Vec<&str>) -> (String, FileLayout) {
    let mut classes: Vec<FieldClass> = raw_fields
        .iter()
        .map(|field| classify_field(field))
        .collect();

    // MediaWiki uses the last non-empty field that is not a recognized option
    // as the caption. Anything else (including unrecognized fields before the
    // caption) is just an option.
    let caption_index = classes
        .iter()
        .rposition(|class| matches!(class, FieldClass::CaptionCandidate));

    for (index, class) in classes.iter_mut().enumerate() {
        if matches!(class, FieldClass::CaptionCandidate) && Some(index) != caption_index {
            *class = FieldClass::Raw;
        }
    }

    let alt_index = classes
        .iter()
        .rposition(|class| matches!(class, FieldClass::Alt));
    for (index, class) in classes.iter_mut().enumerate() {
        if matches!(class, FieldClass::Alt) && Some(index) != alt_index {
            *class = FieldClass::Raw;
        }
    }

    let mut layout_fields = Vec::with_capacity(raw_fields.len());
    let mut options = Vec::new();
    let mut alt_attr = None;
    let mut caption_display = None;

    for (raw, class) in raw_fields.iter().zip(classes.iter()) {
        match class {
            FieldClass::Raw => {
                layout_fields.push(FileField::Raw((*raw).to_string()));
                let option = raw.trim();
                if !option.is_empty() {
                    options.push(option.to_string());
                }
            }
            FieldClass::Alt => {
                let (prefix, value, suffix) = split_alt_field(raw);
                alt_attr = Some(value.clone());
                layout_fields.push(FileField::Alt {
                    prefix,
                    value,
                    suffix,
                });
            }
            FieldClass::CaptionCandidate => {
                let value = raw.trim().to_string();
                caption_display = Some(value.clone());
                layout_fields.push(FileField::Caption {
                    raw: (*raw).to_string(),
                    value,
                });
            }
        }
    }

    let mut tag = format!("<file name=\"{}\"", escape_xml_attr(target));
    if !options.is_empty() {
        tag.push_str(" options=\"");
        tag.push_str(&escape_xml_attr(&options.join("|")));
        tag.push('"');
    }
    if let Some(alt) = &alt_attr {
        tag.push_str(" alt=\"");
        tag.push_str(&escape_xml_attr(alt));
        tag.push('"');
    }

    let output = match caption_display {
        Some(caption) => format!("{tag}>{caption}</file>"),
        None => format!("{tag}/>"),
    };

    (
        output,
        FileLayout {
            target: target.to_string(),
            fields: layout_fields,
        },
    )
}

fn restore_layout(
    attrs: &HashMap<String, String>,
    caption: Option<&str>,
    layout: &FileLayout,
) -> String {
    let target = attrs
        .get("name")
        .and_then(|name| canonical_file_target(name))
        .unwrap_or_else(|| layout.target.clone());

    let mut fields = Vec::with_capacity(layout.fields.len());
    for field in &layout.fields {
        match field {
            FileField::Raw(raw) => fields.push(raw.clone()),
            FileField::Alt {
                prefix,
                value,
                suffix,
            } => {
                let new_value = attrs.get("alt").unwrap_or(value);
                if new_value == value {
                    fields.push(format!("{prefix}{value}{suffix}"));
                } else {
                    fields.push(format!("{prefix}{new_value}{suffix}"));
                }
            }
            FileField::Caption { raw, value } => {
                if let Some(new_caption) = caption {
                    if new_caption.trim() == value {
                        fields.push(raw.clone());
                    } else {
                        fields.push(new_caption.to_string());
                    }
                }
            }
        }
    }

    format_file_link(&target, &fields)
}

fn restore_fallback(attrs: &HashMap<String, String>, caption: Option<&str>) -> String {
    let name = attrs.get("name").cloned().unwrap_or_default();
    let target = canonical_file_target(&name).unwrap_or(name);
    let mut fields = Vec::new();

    if let Some(options) = attrs.get("options") {
        if !options.is_empty() {
            fields.extend(options.split('|').map(str::to_string));
        }
    }
    if let Some(alt) = attrs.get("alt") {
        fields.push(format!("alt={alt}"));
    }
    if let Some(caption) = caption {
        fields.push(caption.to_string());
    }

    format_file_link(&target, &fields)
}

fn format_file_link(target: &str, fields: &[String]) -> String {
    if fields.is_empty() {
        format!("[[{target}]]")
    } else {
        format!("[[{target}|{}]]", fields.join("|"))
    }
}

fn canonical_file_target(raw: &str) -> Option<String> {
    let target = raw.trim();
    let (namespace, rest) = target.split_once(':')?;
    if namespace.eq_ignore_ascii_case("file") || namespace.eq_ignore_ascii_case("image") {
        Some(format!("File:{rest}"))
    } else {
        None
    }
}

fn find_wikilink_end(text: &str, start: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut index = start + 2;

    while index < text.len() {
        let rest = &text[index..];
        if rest.starts_with("[[") {
            depth += 1;
            index += 2;
        } else if rest.starts_with("]]") {
            depth -= 1;
            index += 2;
            if depth == 0 {
                return Some(index);
            }
        } else {
            index += rest.chars().next().unwrap().len_utf8();
        }
    }

    None
}

fn split_top_level_fields(text: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut start = 0;
    let mut index = 0;
    let mut bracket_depth = 0usize;
    let mut brace_depth = 0usize;
    let mut table_depth = 0usize;

    while index < text.len() {
        let rest = &text[index..];
        if rest.starts_with("[[") {
            bracket_depth += 1;
            index += 2;
        } else if rest.starts_with("]]") && bracket_depth > 0 {
            bracket_depth -= 1;
            index += 2;
        } else if rest.starts_with("{{") {
            brace_depth += 1;
            index += 2;
        } else if rest.starts_with("}}") && brace_depth > 0 {
            brace_depth -= 1;
            index += 2;
        } else if rest.starts_with("{|") && bracket_depth == 0 && brace_depth == 0 {
            table_depth += 1;
            index += 2;
        } else if rest.starts_with("|}")
            && table_depth > 0
            && bracket_depth == 0
            && brace_depth == 0
        {
            table_depth -= 1;
            index += 2;
        } else {
            let ch = rest.chars().next().unwrap();
            if ch == '|' && bracket_depth == 0 && brace_depth == 0 && table_depth == 0 {
                fields.push(&text[start..index]);
                start = index + 1;
            }
            index += ch.len_utf8();
        }
    }

    fields.push(&text[start..]);
    fields
}

fn classify_field(field: &str) -> FieldClass {
    let trimmed = field.trim();
    if trimmed.is_empty() {
        return FieldClass::Raw;
    }

    if let Some((key, _value)) = trimmed.split_once('=') {
        let key = key.trim();
        if key.eq_ignore_ascii_case("alt") {
            return FieldClass::Alt;
        }
        if is_named_option(key) {
            return FieldClass::Raw;
        }
    }

    if is_bare_option(trimmed) || is_dimension_option(trimmed) {
        FieldClass::Raw
    } else {
        FieldClass::CaptionCandidate
    }
}

fn is_named_option(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "link"
            | "lang"
            | "page"
            | "class"
            | "upright"
            | "width"
            | "height"
            | "thumb"
            | "thumbnail"
            | "frame"
            | "framed"
            | "frameless"
            | "border"
            | "left"
            | "right"
            | "center"
            | "centre"
            | "none"
            | "lossy"
            | "start"
            | "end"
            | "thumbtime"
            | "muted"
            | "loop"
            | "playsinline"
            | "controls"
    )
}

fn is_bare_option(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "thumb"
            | "thumbnail"
            | "frame"
            | "framed"
            | "frameless"
            | "border"
            | "left"
            | "right"
            | "center"
            | "centre"
            | "none"
            | "baseline"
            | "middle"
            | "sub"
            | "super"
            | "top"
            | "text-top"
            | "bottom"
            | "text-bottom"
            | "upright"
            | "lossy"
            | "loop"
            | "muted"
            | "playsinline"
            | "controls"
            | "start"
            | "end"
    )
}

fn is_dimension_option(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let Some(body) = lower.strip_suffix("px") else {
        return false;
    };
    if body.is_empty() {
        return false;
    }

    let parts: Vec<&str> = body.split('x').collect();
    if parts.len() > 2 {
        return false;
    }
    if parts.len() == 2 && parts[0].is_empty() && parts[1].is_empty() {
        return false;
    }
    parts
        .iter()
        .all(|part| part.is_empty() || part.parse::<f64>().is_ok())
        && parts.iter().any(|part| !part.is_empty())
}

fn split_alt_field(raw: &str) -> (String, String, String) {
    let Some(eq_index) = raw.find('=') else {
        return (raw.to_string(), String::new(), String::new());
    };

    let after = &raw[eq_index + 1..];
    let value = after.trim();
    let start = after.find(value).unwrap_or(0);
    let end = start + value.len();

    (
        raw[..=eq_index + start].to_string(),
        value.to_string(),
        after[end..].to_string(),
    )
}

fn file_tag_regex() -> &'static Regex {
    static FILE_TAG: OnceLock<Regex> = OnceLock::new();
    FILE_TAG.get_or_init(|| {
        Regex::new(r#"(?s)<file\s+(?P<attrs>[^>]*?)(?:/>|>(?P<caption>.*?)</file>)"#)
            .expect("file tag regex is valid")
    })
}

fn parse_attrs(attrs: &str) -> HashMap<String, String> {
    static ATTR: OnceLock<Regex> = OnceLock::new();
    let attr = ATTR.get_or_init(|| {
        Regex::new(r#"(?P<key>[A-Za-z_:][A-Za-z0-9_:.-]*)\s*=\s*"(?P<value>[^"]*)""#)
            .expect("file attribute regex is valid")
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

    #[test]
    fn stub_exposes_file_filename_options_alt_and_caption() {
        let wikitext = "[[File:Soja texturiert.jpg|thumb|left|alt=Textured soy chunks|Textured soy chunks used in cooking]]";
        let (stubbed, data) = stub_files(wikitext);

        assert_eq!(
            stubbed,
            "<file name=\"File:Soja texturiert.jpg\" options=\"thumb|left\" alt=\"Textured soy chunks\">Textured soy chunks used in cooking</file>"
        );
        assert!(data.contains_key("File:Soja texturiert.jpg#1"));
        assert_eq!(restub_files(&stubbed, &data), wikitext);
    }

    #[test]
    fn image_namespace_is_canonicalized_to_file() {
        let (stubbed, data) = stub_files("[[Image:Old.jpg|thumb|A caption]]");

        assert_eq!(
            stubbed,
            "<file name=\"File:Old.jpg\" options=\"thumb\">A caption</file>"
        );
        assert_eq!(
            restub_files(&stubbed, &data),
            "[[File:Old.jpg|thumb|A caption]]"
        );
    }

    #[test]
    fn file_without_caption_uses_self_closing_tag() {
        let wikitext = "[[File:Example.jpg|thumb|200px|left]]";
        let (stubbed, data) = stub_files(wikitext);

        assert_eq!(
            stubbed,
            "<file name=\"File:Example.jpg\" options=\"thumb|200px|left\"/>"
        );
        assert_eq!(restub_files(&stubbed, &data), wikitext);
    }

    #[test]
    fn file_without_options_uses_only_name() {
        let wikitext = "[[File:Example.jpg]]";
        let (stubbed, data) = stub_files(wikitext);

        assert_eq!(stubbed, "<file name=\"File:Example.jpg\"/>");
        assert_eq!(restub_files(&stubbed, &data), wikitext);
    }

    #[test]
    fn translated_caption_and_alt_restub_with_original_field_order() {
        let wikitext = "[[File:Example.jpg|thumb|alt=Original alt|200px|Original caption]]";
        let (stubbed, data) = stub_files(wikitext);

        assert_eq!(
            stubbed,
            "<file name=\"File:Example.jpg\" options=\"thumb|200px\" alt=\"Original alt\">Original caption</file>"
        );

        let translated = stubbed
            .replace("Original alt", "คำอธิบายภาพ")
            .replace("Original caption", "คำบรรยายภาพ");
        assert_eq!(
            restub_files(&translated, &data),
            "[[File:Example.jpg|thumb|alt=คำอธิบายภาพ|200px|คำบรรยายภาพ]]"
        );
    }

    #[test]
    fn leaves_non_file_links_and_bare_image_links_alone() {
        let wikitext = "[[Image|the Image article]] [[Category:Things]] [[Target|Label]]";
        let (stubbed, data) = stub_files(wikitext);

        assert_eq!(stubbed, wikitext);
        assert!(data.is_empty());
    }

    #[test]
    fn caption_with_pipe_and_nested_markup_round_trips() {
        let wikitext = "[[File:Example.jpg|thumb|A [[Target|Label]] and {{small|text|more}}]]";
        let (stubbed, data) = stub_files(wikitext);

        assert_eq!(
            stubbed,
            "<file name=\"File:Example.jpg\" options=\"thumb\">A [[Target|Label]] and {{small|text|more}}</file>"
        );
        assert_eq!(restub_files(&stubbed, &data), wikitext);
    }

    #[test]
    fn caption_with_wikitable_pipes_keeps_the_whole_table_in_the_caption() {
        let wikitext = "[[File:Koppen subarctic world map 1991-2020 -3C borderless.png|thumb|right|upright=1.8|''ภูมิอากาศแบบกึ่งอาร์กติก'' ทั่วโลกในช่วง ค.ศ. 1991–2020 โดยใช้เกณฑ์อุณหภูมิเดือนที่หนาวที่สุด {{cvt|-3|C|F}}\n{|\n|- valign=top\n|| {{legend|#4a7ebb|Dsc}}\n{{legend|#7fb0d8|Dsd}}\n|width=5|\n|| {{legend|#0077ff|Dwc}}\n|}\n]]";
        let (stubbed, data) = stub_files(wikitext);

        assert!(stubbed.starts_with(
            "<file name=\"File:Koppen subarctic world map 1991-2020 -3C borderless.png\" options=\"thumb|right|upright=1.8\">"
        ));
        assert!(stubbed.contains("''ภูมิอากาศแบบกึ่งอาร์กติก''"));
        assert!(stubbed.contains("{{cvt|-3|C|F}}"));
        assert!(stubbed.contains("{{legend|#4a7ebb|Dsc}}"));
        assert!(stubbed.contains("|width=5|"));
        assert!(stubbed.ends_with("|}</file>"));
        assert!(!stubbed.contains("options=\"thumb|right|upright=1.8|''"));
        assert_eq!(restub_files(&stubbed, &data), wikitext);
    }

    #[test]
    fn empty_trailing_field_does_not_replace_the_caption() {
        let wikitext = "[[File:Example.jpg|thumb|A caption|]]";
        let (stubbed, data) = stub_files(wikitext);

        assert_eq!(
            stubbed,
            "<file name=\"File:Example.jpg\" options=\"thumb\">A caption</file>"
        );
        assert_eq!(restub_files(&stubbed, &data), wikitext);
    }

    #[test]
    fn fallback_restub_handles_a_hand_written_file_tag() {
        assert_eq!(
            restub_files(
                "<file name=\"File:Example.jpg\" options=\"thumb\" alt=\"Alt\">Caption</file>",
                &HashMap::new(),
            ),
            "[[File:Example.jpg|thumb|alt=Alt|Caption]]"
        );
    }

    #[tokio::test]
    async fn file_job_round_trips_through_stub_and_restub() {
        let job = FilePipelineJob::new();
        let wikitext = "[[File:Example.jpg|thumb|Caption]]";
        let (stubbed, data) = job.stub(wikitext).await;

        assert_eq!(
            stubbed,
            "<file name=\"File:Example.jpg\" options=\"thumb\">Caption</file>"
        );
        assert_eq!(job.restub(&stubbed, &data), wikitext);
    }
}

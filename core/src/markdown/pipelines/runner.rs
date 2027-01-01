use crate::error::Result;
use crate::wiki::{wikipedia_client, RawFetcher};

use super::{
    CategoryPipelineJob, FilePipelineJob, LinkPipelineJob, Pipeline, ReferencePipelineJob,
    TemplatePipelineJob, TitlePipelineJob, TEMPLATE_WHITELIST,
};

/// The default pipeline: stub with [`Pipeline::stub`], restore with
/// [`Pipeline::restub`].
///
/// Jobs run in this order when stubbing and in reverse order when restubbing:
/// references, links (with target replacement enabled via an English Wikipedia
/// fetcher), files, categories (with the same target replacement), titles, and
/// templates (using the fallback whitelist).
///
/// Files run after links so links inside file captions are stubbed first, and
/// restub before links so those caption links are restored back into wikitext.
/// Categories run after files and before templates so category tags are
/// preserved inside files and templates.
pub async fn default_pipeline() -> Result<Pipeline> {
    default_pipeline_with_whitelist(TEMPLATE_WHITELIST).await
}

/// Like [`default_pipeline`], but keeps templates matching `whitelist` inline.
pub async fn default_pipeline_with_whitelist(whitelist: &[&str]) -> Result<Pipeline> {
    let client = wikipedia_client("en").await?;
    let fetcher = RawFetcher::new(client);
    Ok(pipeline_with_fetcher_jobs(
        LinkPipelineJob::with_replace_target(fetcher.clone()),
        CategoryPipelineJob::with_replace_target(fetcher),
        whitelist,
    ))
}

/// Builds the pipeline without a fetcher, for callers that only need
/// stubbing without target replacement or restubbing.
pub fn pipeline_without_fetcher_with_whitelist(whitelist: &[&str]) -> Pipeline {
    pipeline_with_fetcher_jobs(
        LinkPipelineJob::new(),
        CategoryPipelineJob::new(),
        whitelist,
    )
}

fn pipeline_with_fetcher_jobs(
    link_job: LinkPipelineJob,
    category_job: CategoryPipelineJob,
    whitelist: &[&str],
) -> Pipeline {
    let mut pipeline = Pipeline::new_empty();
    pipeline.add_job(Box::new(ReferencePipelineJob::new()));
    pipeline.add_job(Box::new(link_job));
    pipeline.add_job(Box::new(FilePipelineJob::new()));
    pipeline.add_job(Box::new(category_job));
    pipeline.add_job(Box::new(TitlePipelineJob::new()));
    pipeline.add_job(Box::new(TemplatePipelineJob::new(whitelist)));
    pipeline
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn default_pipeline_resolves_thai_link_targets() {
        let pipeline = default_pipeline().await.unwrap();
        let (stubbed, stub_data) = pipeline.stub("[[Hello world|Hello]]").await;

        assert!(stubbed.starts_with("[Hello]("));
        assert!(!stubbed.contains("Hello world"));
        assert!(stub_data.is_empty());
    }

    #[tokio::test]
    async fn default_pipeline_stubs_files_after_links_in_captions() {
        let pipeline = pipeline_without_fetcher_with_whitelist(TEMPLATE_WHITELIST);
        let wikitext = "[[File:Example.jpg|thumb|See [[Target|Label]] and {{small|hello}}]]";
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        assert!(stubbed.contains(
            "<file name=\"File:Example.jpg\" options=\"thumb\">See [Label](Target) and <small p1=\"hello\"/></file>"
        ));
        assert!(stub_data.contains_key("files"));
        assert_eq!(pipeline.restub(&stubbed, &stub_data), wikitext);
    }

    #[tokio::test]
    async fn default_pipeline_resolves_thai_category_targets() {
        let pipeline = default_pipeline().await.unwrap();
        let (stubbed, _) = pipeline
            .stub("[[Category:Science]] [[Category:Abc|linkincategory]]")
            .await;

        assert_eq!(
            stubbed,
            "<category>วิทยาศาสตร์</category> <category title=\"linkincategory\">Abc</category>"
        );
    }

    #[tokio::test]
    async fn default_pipeline_stubs_categories_and_round_trips_them_inside_templates() {
        let pipeline = pipeline_without_fetcher_with_whitelist(TEMPLATE_WHITELIST);
        let wikitext = "Text [[Category:Science]]\n{{small|[[Category:Arts|sort]]}}";
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        assert_eq!(
            stubbed,
            "Text <category>Science</category>\n<small><params key=\"p1\"><category title=\"sort\">Arts</category></params></small>"
        );
        assert!(!stub_data.contains_key("categories"));
        assert_eq!(pipeline.restub(&stubbed, &stub_data), wikitext);
    }

    #[tokio::test]
    async fn default_pipeline_round_trips_category_special_characters() {
        let pipeline = pipeline_without_fetcher_with_whitelist(TEMPLATE_WHITELIST);
        let wikitext = "[[Category:AT&T|a & \"b\" <c>]]";
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        assert_eq!(
            stubbed,
            "<category title=\"a &amp; &quot;b&quot; &lt;c&gt;\">AT&T</category>"
        );
        assert_eq!(pipeline.restub(&stubbed, &stub_data), wikitext);
    }

    #[tokio::test]
    async fn default_pipeline_stubs_categories_inside_file_captions() {
        let pipeline = pipeline_without_fetcher_with_whitelist(TEMPLATE_WHITELIST);
        let wikitext = "[[File:Example.jpg|thumb|Caption [[Category:Science]]]]";
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        assert_eq!(
            stubbed,
            "<file name=\"File:Example.jpg\" options=\"thumb\">Caption <category>Science</category></file>"
        );
        assert_eq!(pipeline.restub(&stubbed, &stub_data), wikitext);
    }

    #[tokio::test]
    async fn default_pipeline_round_trips_file_inside_template() {
        let pipeline = pipeline_without_fetcher_with_whitelist(TEMPLATE_WHITELIST);
        let wikitext = "{{Infobox\n| image = [[File:Example.jpg|thumb|left|Caption]]\n}}";
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        assert_eq!(
            stubbed,
            "<template-m name=\"Infobox\"><params key=\"image\"><file name=\"File:Example.jpg\" options=\"thumb|left\">Caption</file></params></template-m>"
        );
        assert_eq!(pipeline.restub(&stubbed, &stub_data), wikitext);
    }

    #[tokio::test]
    async fn default_pipeline_round_trips_file_with_wikitable_caption_and_legend() {
        let pipeline = pipeline_without_fetcher_with_whitelist(TEMPLATE_WHITELIST);
        let wikitext = "[[File:Koppen subarctic world map 1991-2020 -3C borderless.png|thumb|right|upright=1.8|''ภูมิอากาศแบบกึ่งอาร์กติก'' ทั่วโลกในช่วง ค.ศ. 1991–2020 โดยใช้เกณฑ์อุณหภูมิเดือนที่หนาวที่สุด {{cvt|-3|C|F}}\n{|\n|- valign=top\n|| {{legend|#4a7ebb|Dsc}}\n{{legend|#7fb0d8|Dsd}}\n|width=5|\n|| {{legend|#0077ff|Dwc}}\n|}\n]]";
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        assert!(stubbed.starts_with(
            "<file name=\"File:Koppen subarctic world map 1991-2020 -3C borderless.png\" options=\"thumb|right|upright=1.8\">"
        ));
        assert!(stubbed.contains("<cvt p1=\"-3\" p2=\"C\" p3=\"F\"/>"));
        assert!(stubbed.contains("<legend p1=\"#4a7ebb\" p2=\"Dsc\"/>"));
        assert!(stubbed.contains("|width=5|"));
        assert!(!stubbed.contains("options=\"thumb|right|upright=1.8|"));
        assert_eq!(pipeline.restub(&stubbed, &stub_data), wikitext);
    }

    #[tokio::test]
    async fn default_pipeline_round_trips_file_with_wikitable_caption_inside_template() {
        let pipeline = pipeline_without_fetcher_with_whitelist(&["infobox*", "legend"]);
        let wikitext = "{{Infobox\n| image = [[File:Example.jpg|thumb|right|upright=1.8|Caption {{legend|#fff|A}}\n{|\n|- valign=top\n|| {{legend|#000|B}}\n|width=5|\n|}\n]]\n}}";
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        assert!(stubbed.contains(
            "<params key=\"image\"><file name=\"File:Example.jpg\" options=\"thumb|right|upright=1.8\">"
        ));
        assert!(stubbed.contains("<legend p1=\"#fff\" p2=\"A\"/>"));
        assert!(stubbed.contains("<legend p1=\"#000\" p2=\"B\"/>"));
        assert!(!stubbed.contains("options=\"thumb|right|upright=1.8|"));
        assert_eq!(pipeline.restub(&stubbed, &stub_data), wikitext);
    }

    #[tokio::test]
    async fn default_pipeline_round_trips_references_titles_and_templates() {
        let pipeline = default_pipeline().await.unwrap();
        let wikitext =
            "== Title ==\n{{small|hello}} {{Outer|name=Example}} <ref name=\"source\">Citation</ref>";
        let (stubbed, stub_data) = pipeline.stub(wikitext).await;

        assert!(stubbed.contains("## Title"));
        assert!(stubbed.contains("<small p1=\"hello\"/>"));
        assert!(stubbed.contains("<template-s name=\"Outer#1\"/>"));
        assert!(stubbed.contains("[^source]"));
        assert!(stub_data.contains_key("references"));
        assert!(stub_data.contains_key("templates"));
        assert_eq!(pipeline.restub(&stubbed, &stub_data), wikitext);
    }
}

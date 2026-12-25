use crate::error::Result;
use crate::wiki::{wikipedia_client, RawFetcher};

use super::{
    LinkPipelineJob, Pipeline, ReferencePipelineJob, TemplatePipelineJob, TitlePipelineJob,
    TEMPLATE_WHITELIST,
};

/// The default pipeline: stub with [`Pipeline::stub`], restore with
/// [`Pipeline::restub`].
///
/// Jobs run in this order when stubbing and in reverse order when restubbing:
/// references, links (with target replacement enabled via an English Wikipedia
/// fetcher), titles, and templates (using the fallback whitelist).
pub async fn default_pipeline() -> Result<Pipeline> {
    default_pipeline_with_whitelist(TEMPLATE_WHITELIST).await
}

/// Like [`default_pipeline`], but keeps templates matching `whitelist` inline.
pub async fn default_pipeline_with_whitelist(whitelist: &[&str]) -> Result<Pipeline> {
    let client = wikipedia_client("en").await?;
    Ok(pipeline_with_link_job(
        LinkPipelineJob::with_replace_target(RawFetcher::new(client)),
        whitelist,
    ))
}

/// Builds the pipeline without a link fetcher, for callers that only need
/// stubbing without target replacement or restubbing.
pub fn pipeline_without_fetcher_with_whitelist(whitelist: &[&str]) -> Pipeline {
    pipeline_with_link_job(LinkPipelineJob::new(), whitelist)
}

fn pipeline_with_link_job(link_job: LinkPipelineJob, whitelist: &[&str]) -> Pipeline {
    let mut pipeline = Pipeline::new_empty();
    pipeline.add_job(Box::new(ReferencePipelineJob::new()));
    pipeline.add_job(Box::new(link_job));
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

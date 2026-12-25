use crate::error::Result;
use crate::wiki::{wikipedia_client, RawFetcher};

use super::{LinkPipelineJob, Pipeline};

/// The default pipeline: stub with [`Pipeline::stub`], restore with
/// [`Pipeline::restub`].
///
/// For now it converts wikilinks to Markdown links via [`LinkPipelineJob`]
/// with target replacement enabled, using an English Wikipedia fetcher to
/// resolve link targets to their Thai titles (or canonical redirect titles).
pub async fn default_pipeline() -> Result<Pipeline> {
    let client = wikipedia_client("en").await?;
    let mut pipeline = Pipeline::new_empty();
    pipeline.add_job(Box::new(LinkPipelineJob::with_replace_target(
        RawFetcher::new(client),
    )));
    Ok(pipeline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn default_pipeline_resolves_thai_link_targets() {
        let pipeline = default_pipeline().await.unwrap();
        let (stubbed, config) = pipeline.stub("[[Hello world|Hello]]").await;

        assert!(stubbed.starts_with("[Hello]("));
        assert!(!stubbed.contains("Hello world"));
        assert!(config.is_empty());
    }
}

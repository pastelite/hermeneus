mod pipelines;
mod stubbed_page;

pub use pipelines::TEMPLATE_WHITELIST;
pub(crate) use pipelines::{pipeline_without_fetcher_with_whitelist, Pipeline, StubData};
pub use stubbed_page::StubbedPage;

/// Restores a [`StubbedPage`] to MediaWiki wikitext.
pub fn restub_page(page: &StubbedPage) -> String {
    page.restub()
}

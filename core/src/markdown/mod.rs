mod pipelines;
mod restub;
mod stub;
mod stubbed_page;
mod template_new;

pub use stub::TEMPLATE_WHITELIST;
pub use stubbed_page::StubbedPage;

/// Restores a [`StubbedPage`] to MediaWiki wikitext.
pub fn restub_page(page: &StubbedPage) -> String {
    page.restub()
}

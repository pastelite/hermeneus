// This is some idea on how to make entire markdown system more understandable.
// Basically a pipeline

mod category;
mod file;
mod link;
mod reference;
mod runner;
mod template;
mod title;

pub use category::CategoryPipelineJob;
pub use file::FilePipelineJob;
pub use link::LinkPipelineJob;
pub use reference::ReferencePipelineJob;
pub use runner::{
    default_pipeline, default_pipeline_with_whitelist, pipeline_without_fetcher_with_whitelist,
};
pub use template::{TemplatePipelineJob, TEMPLATE_WHITELIST};
pub use title::TitlePipelineJob;

use std::{collections::HashMap, future::Future, pin::Pin};

/// Saved stubbing data for a whole pipeline: job key -> that job's data map.
pub type StubData = HashMap<String, HashMap<String, String>>;

pub trait PipelineJob {
    /// Key used to store this job's data in the pipeline stub data.
    fn data_key(&self) -> &'static str {
        "default"
    }

    // get input, output the stubbed page and the data needed to restore it.
    // Async because jobs may need to fetch (e.g. resolve link targets);
    // a boxed future keeps the trait dyn-compatible.
    fn stub<'a>(
        &'a self,
        input: &'a str,
    ) -> Pin<Box<dyn Future<Output = (String, HashMap<String, String>)> + 'a>>;

    // restub back with input and the saved data
    fn restub(&self, input: &str, data: &HashMap<String, String>) -> String;
}
pub struct Pipeline {
    pub jobs: Vec<Box<dyn PipelineJob>>,
}

impl Pipeline {
    pub fn new_empty() -> Self {
        Self::new(Vec::new())
    }

    pub fn new(jobs: Vec<Box<dyn PipelineJob>>) -> Self {
        Self { jobs }
    }

    pub fn add_job(&mut self, job: Box<dyn PipelineJob>) {
        self.jobs.push(job);
    }

    pub async fn stub(&self, input: &str) -> (String, StubData) {
        let mut output = input.to_string();
        let mut stub_data = StubData::new();

        for job in &self.jobs {
            let (stubbed, job_data) = job.stub(&output).await;
            output = stubbed;
            if !job_data.is_empty() {
                stub_data
                    .entry(job.data_key().to_string())
                    .or_default()
                    .extend(job_data);
            }
        }

        (output, stub_data)
    }

    pub fn restub(&self, input: &str, stub_data: &StubData) -> String {
        let mut output = input.to_string();
        let empty = HashMap::new();

        // Stubbing applies jobs in order, so restubbing must undo them in
        // reverse order.
        for job in self.jobs.iter().rev() {
            let job_data = stub_data.get(job.data_key()).unwrap_or(&empty);
            output = job.restub(&output, job_data);
        }

        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::pin::Pin;

    struct MarkJob(&'static str);

    impl PipelineJob for MarkJob {
        fn stub<'a>(
            &'a self,
            input: &'a str,
        ) -> Pin<Box<dyn Future<Output = (String, HashMap<String, String>)> + 'a>> {
            let mark = self.0;
            Box::pin(async move { (format!("{input}{mark}"), HashMap::new()) })
        }

        fn restub(&self, input: &str, _data: &HashMap<String, String>) -> String {
            format!("{input}{}", self.0)
        }
    }

    struct DataJob {
        key: &'static str,
        value: &'static str,
    }

    impl PipelineJob for DataJob {
        fn data_key(&self) -> &'static str {
            self.key
        }

        fn stub<'a>(
            &'a self,
            input: &'a str,
        ) -> Pin<Box<dyn Future<Output = (String, HashMap<String, String>)> + 'a>> {
            let value = self.value;
            Box::pin(async move {
                (
                    format!("{input}<{value}>"),
                    HashMap::from([("value".to_string(), value.to_string())]),
                )
            })
        }

        fn restub(&self, input: &str, data: &HashMap<String, String>) -> String {
            let value = data.get("value").map(String::as_str).unwrap_or("");
            input.replace(&format!("<{value}>"), value)
        }
    }

    #[tokio::test]
    async fn pipeline_restub_runs_jobs_in_reverse_order() {
        let pipeline = Pipeline::new(vec![Box::new(MarkJob("-a")), Box::new(MarkJob("-b"))]);
        let (stubbed, stub_data) = pipeline.stub("x").await;

        assert_eq!(stubbed, "x-a-b");
        assert_eq!(pipeline.restub(&stubbed, &stub_data), "x-a-b-b-a");
    }

    #[tokio::test]
    async fn pipeline_stub_data_is_separated_by_job() {
        let pipeline = Pipeline::new(vec![
            Box::new(DataJob {
                key: "first",
                value: "a",
            }),
            Box::new(DataJob {
                key: "second",
                value: "b",
            }),
        ]);
        let (stubbed, stub_data) = pipeline.stub("x").await;

        assert_eq!(stubbed, "x<a><b>");
        assert_eq!(
            stub_data
                .get("first")
                .and_then(|data| data.get("value"))
                .map(String::as_str),
            Some("a")
        );
        assert_eq!(
            stub_data
                .get("second")
                .and_then(|data| data.get("value"))
                .map(String::as_str),
            Some("b")
        );
        assert_eq!(pipeline.restub(&stubbed, &stub_data), "xab");
    }
}

// This is some idea on how to make entire markdown system more understandable.
// Basically a pipeline

mod link;
mod runner;

pub use link::LinkPipelineJob;

use std::{collections::HashMap, future::Future, pin::Pin};

pub trait PipelineJob {
    // get input, output the stubbed page and a config in case of future stubbing.
    // Async because jobs may need to fetch (e.g. resolve link targets);
    // a boxed future keeps the trait dyn-compatible.
    fn stub<'a>(
        &'a self,
        input: &'a str,
    ) -> Pin<Box<dyn Future<Output = (String, HashMap<String, String>)> + Send + 'a>>;

    // restub back with input and the saved config
    fn restub(&self, input: &str, map: &HashMap<String, String>) -> String;
}
pub struct Pipeline {
    pub jobs: Vec<Box<dyn PipelineJob>>,
}

impl Pipeline {
    pub fn new_empty() -> Self {
        Self { jobs: Vec::new() }
    }

    pub fn new(jobs: Vec<Box<dyn PipelineJob>>) -> Self {
        Self { jobs }
    }

    pub fn add_job(&mut self, job: Box<dyn PipelineJob>) {
        self.jobs.push(job);
    }

    pub async fn stub(&self, input: &str) -> (String, HashMap<String, String>) {
        let mut output = input.to_string();
        let mut config = HashMap::new();

        for job in &self.jobs {
            let (stubbed, job_config) = job.stub(&output).await;
            output = stubbed;
            config.extend(job_config);
        }

        (output, config)
    }

    pub fn restub(&self, input: &str, config: &HashMap<String, String>) -> String {
        let mut output = input.to_string();

        for job in &self.jobs {
            output = job.restub(&output, config);
        }

        output
    }
}

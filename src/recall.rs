use anyhow::Result;

mod engine;
mod git;
mod model;
mod objects;
mod path;
mod reachability;
mod render;

pub(crate) use model::{ContextKind, RecallOptions};
pub(crate) use path::Locality;
pub(crate) use render::OutputFormat;

pub(crate) fn run(options: &RecallOptions, format: OutputFormat, max_bytes: usize) -> Result<String> {
    let output = engine::run(options)?;
    render::render(output, format, max_bytes)
}

use std::path::PathBuf;

use anyhow::Result;
use clap::{ArgMatches, CommandFactory, FromArgMatches, Parser};

use crate::recall::model::ContextKind;
use crate::recall::path::Locality;
use crate::recall::render::OutputFormat;
use crate::recall::{recall, render};

const ABOUT: &str = "Find relevant project reasoning in Git history and notes";
const LONG_ABOUT: &str = "Find relevant project reasoning in Git commit messages and \
    refs/notes/commits.\n\n\
    With no selectors or filters, recall reports the current branch's commits after its \
    branch-note anchor, or up to its latest 20 first-parent commits when no anchor exists. \
    It is read-only unless --prompts is given: without --prompts it does not change refs, \
    notes, the index, or the working tree. With --prompts, recall may also record missing \
    prompt provenance for the reported commits in the local-only refs/notes/prompts ref \
    (never pushed or fetched automatically).";

#[derive(Debug, Parser)]
#[command(name = "recall", version, about = ABOUT, long_about = LONG_ABOUT)]
pub(crate) struct Cli {
    /// Include commits touching this path. May be repeated.
    #[arg(long, value_name = "PATH")]
    pub(crate) path: Vec<PathBuf>,

    /// How far to widen path queries: only the path, its parent, or ancestors.
    #[arg(long, value_enum, default_value_t = Locality::Exact)]
    pub(crate) locality: Locality,

    /// Include commits matching a conventional scope, legacy label, or path name.
    #[arg(long, value_name = "SCOPE", value_parser = parse_scope)]
    pub(crate) scope: Vec<String>,

    /// Keep only evidence with one of these context kinds.
    #[arg(long, value_enum, value_name = "KIND")]
    pub(crate) kind: Vec<ContextKind>,

    /// Keep evidence containing this case-insensitive literal text.
    #[arg(long, value_name = "TEXT")]
    pub(crate) search: Option<String>,

    /// Include commits touching staged, unstaged, and untracked paths.
    #[arg(long)]
    pub(crate) changed: bool,

    /// Select one commit or reference directly.
    #[arg(long, value_name = "REV", conflicts_with_all = ["path", "scope", "changed"])]
    pub(crate) commit: Option<String>,

    /// Include the complete commit message and note; requires --commit.
    #[arg(long, requires = "commit", conflicts_with = "kind")]
    pub(crate) full: bool,

    /// Limit the number of returned commits. Omitted records are reported.
    #[arg(long, value_name = "COUNT", value_parser = parse_limit)]
    pub(crate) limit: Option<usize>,

    /// Include recorded user prompts for each commit, recording missing ones in refs/notes/prompts.
    #[arg(long)]
    pub(crate) prompts: bool,

    /// Output as compact text or structured JSON.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,

    /// Maximum output bytes (0 disables the budget). Evidence blocks are never split.
    #[arg(long, value_name = "BYTES", default_value_t = 12_000)]
    max_bytes: usize,
}

fn parse_limit(value: &str) -> Result<usize, String> {
    let count = value
        .parse::<usize>()
        .map_err(|error| format!("expected a positive count: {error}"))?;
    if count == 0 {
        return Err("count must be greater than zero".to_owned());
    }
    Ok(count)
}

fn parse_scope(value: &str) -> Result<String, String> {
    if value.is_empty() {
        return Err("scope cannot be empty".to_owned());
    }
    Ok(value.to_owned())
}

pub(crate) fn command() -> clap::Command {
    Cli::command()
        .name("recall")
        .about(ABOUT)
        .long_about(LONG_ABOUT)
}

pub(crate) fn run(matches: &ArgMatches) -> Result<()> {
    let cli = Cli::from_arg_matches(matches)?;
    let result = recall::run(&cli)?;
    print!("{}", render::render(result, cli.format, cli.max_bytes)?);
    Ok(())
}

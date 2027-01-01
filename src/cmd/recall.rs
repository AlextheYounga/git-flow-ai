use std::path::PathBuf;

use anyhow::Result;
use clap::{ArgMatches, Command, CommandFactory, FromArgMatches, Parser};

use crate::{
    errors::FlowError,
    recall::{self, ContextKind, Locality, OutputFormat, RecallOptions},
};

const ABOUT: &str = "Find relevant project reasoning in Git history and notes";
const LONG_ABOUT: &str = "Find relevant project reasoning in Git commit messages and \
    refs/notes/commits.\n\n\
    With no selectors or filters, recall reports the current branch's commits after its \
    branch-note anchor, or up to its latest 20 first-parent commits when no anchor exists. \
    Plain recall includes user prompts when gitflow.prompts.enabled is true (the default) and \
    model authorship when gitflow.authorship.mode is notes or coauthor (notes is the default). \
    When enabled, recall may lazily record missing prompt provenance in the local-only \
    refs/notes/prompts ref. In notes mode it may also lazily record missing model authorship in \
    the local-only refs/notes/authorship ref; coauthor mode reports public Co-authored-by \
    trailers without creating refs/notes/authorship. Neither ref is pushed or fetched \
    automatically. With gitflow.prompts.enabled=false plain recall omits prompts, and with \
    gitflow.authorship.mode=none plain recall omits model authorship; explicit --prompts or \
    --authorship still reads already-stored notes or trailers without deriving new records when \
    its setting is disabled. Recall never changes refs/notes/commits, the index, or the working \
    tree.";

#[derive(Debug, Parser)]
#[command(name = "recall", version, about = ABOUT, long_about = LONG_ABOUT)]
struct Cli {
    /// Include commits touching this path. May be repeated.
    #[arg(long, value_name = "PATH")]
    path: Vec<PathBuf>,

    /// How far to widen path queries: only the path, its parent, or ancestors.
    #[arg(long, value_enum, default_value_t = Locality::Exact)]
    locality: Locality,

    /// Include commits matching a conventional scope, legacy label, or path name.
    #[arg(long, value_name = "SCOPE", value_parser = parse_scope)]
    scope: Vec<String>,

    /// Keep only evidence with one of these context kinds.
    #[arg(long, value_enum, value_name = "KIND")]
    kind: Vec<ContextKind>,

    /// Keep evidence containing this case-insensitive literal text.
    #[arg(long, value_name = "TEXT")]
    search: Option<String>,

    /// Include commits touching staged, unstaged, and untracked files.
    #[arg(long)]
    changed: bool,

    /// Select one commit or reference directly.
    #[arg(long, value_name = "REV", conflicts_with_all = ["path", "scope", "changed"])]
    commit: Option<String>,

    /// Include the complete commit message and note; requires --commit.
    #[arg(long, requires = "commit", conflicts_with = "kind")]
    full: bool,

    /// Limit the number of returned commits. Omitted records are reported.
    #[arg(long, value_name = "COUNT", value_parser = parse_limit)]
    limit: Option<usize>,

    /// Include recorded user prompts (automatic when gitflow.prompts.enabled is true).
    #[arg(long)]
    prompts: bool,

    /// Include recorded model authorship (automatic when gitflow.authorship.mode is notes or coauthor).
    #[arg(long)]
    authorship: bool,

    /// Output as compact text or structured JSON.
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,

    /// Maximum output bytes (0 disables the budget). Evidence blocks are never split.
    #[arg(long, value_name = "BYTES", default_value_t = 12_000)]
    max_bytes: usize,
}

impl From<Cli> for RecallOptions {
    fn from(cli: Cli) -> Self {
        Self {
            path: cli.path,
            locality: cli.locality,
            scope: cli.scope,
            search: cli.search,
            kind: cli.kind,
            changed: cli.changed,
            commit: cli.commit,
            full: cli.full,
            limit: cli.limit,
            prompts: cli.prompts,
            authorship: cli.authorship,
        }
    }
}

fn parse_limit(value: &str) -> Result<usize, String> {
    let count = value.parse::<usize>().map_err(|error| format!("expected a positive count: {error}"))?;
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

pub fn command() -> Command {
    Cli::command().name("recall").about(ABOUT).long_about(LONG_ABOUT)
}

pub fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    run_inner(matches).map_err(|error| FlowError::External(format!("{error:#}")))
}

fn run_inner(matches: &ArgMatches) -> Result<()> {
    let cli = Cli::from_arg_matches(matches)?;
    let format = cli.format;
    let max_bytes = cli.max_bytes;
    let options = RecallOptions::from(cli);
    let rendered = recall::run(&options, format, max_bytes)?;
    print!("{rendered}");
    Ok(())
}

mod add;
mod input;
mod inspect;
mod review;
mod sync;
mod target;

use std::env;

use clap::{Arg, ArgAction, ArgGroup, ArgMatches, Command};

use crate::{errors::FlowError, note_reminders, recall::ContextKind};

pub(super) const DEFAULT_NOTES_REF: &str = "commits";

const ABOUT: &str = "Add, inspect, and synchronize Git notes";
const LONG_ABOUT: &str = "Add, inspect, and synchronize Git notes.\n\n\
    `add` writes structured reasoning entries or arbitrary Markdown to refs/notes/commits on a \
    branch note anchor or an explicit commit. `review` records dated review Markdown on the same \
    notes ref, tied to the reviewed commit. `list` and `view` inspect any notes ref (default: \
    refs/notes/commits) and never modify the repository. `push`, `pull`, and `sync` transfer only \
    refs/notes/commits to or from a remote.\n\n\
    Agents looking for project reasoning should run 'git flow recall' first: it searches commit \
    messages and refs/notes/commits with scope, path, kind, and output-budget filters. Branch \
    workflow commands (publish, track, finish) already synchronize notes tied to topic branch anchors.";
const REMOTE_ABOUT: &str = "\
    Transfer refs/notes/commits directly, independent of any branch lifecycle command.\n\n\
    Branch workflow commands (publish, track, finish) synchronize notes tied to topic branch anchors \
    automatically. These commands do the same transfer on demand for refs/notes/commits only and never \
    touch other notes refs.";

pub(super) fn command() -> Command {
    Command::new("notes")
        .about(ABOUT)
        .long_about(LONG_ABOUT)
        .subcommand(
            Command::new("add")
                .about("Add a structured entry or Markdown to refs/notes/commits")
                .long_about(
                    "Add an entry to refs/notes/commits on the current branch's note anchor or an \
                     explicit commit.\n\n\
                     With --kind and --message, the entry is written as a labelled paragraph such as \
                     'decision: ...' that 'git flow recall' reports as reasoning. Without those \
                     options, Markdown is read from stdin and stored without adding a heading or \
                     label.\n\n\
                     The note is created when absent. Existing note content is preserved and separated \
                     from the new entry by a blank line. This command does not push or synchronize notes.",
                )
                .arg(branch_arg())
                .arg(commit_arg())
                .group(target_group())
                .arg(
                    Arg::new("kind")
                        .long("kind")
                        .value_name("KIND")
                        .value_parser(clap::value_parser!(ContextKind))
                        .requires("message")
                        .help("Structured entry kind: intent, decision, rejected, constraint, or learned"),
                )
                .arg(
                    Arg::new("message")
                        .long("message")
                        .value_name("TEXT")
                        .requires("kind")
                        .help("Structured entry text; requires --kind"),
                ),
        )
        .subcommand(
            Command::new("review")
                .about("Record dated review Markdown in refs/notes/commits")
                .long_about(
                    "Record a review in refs/notes/commits on the current branch's note anchor or an \
                     explicit commit.\n\n\
                     Review Markdown is read from stdin and appended as a separate dated record. The \
                     reviewed commit defaults to HEAD and is recorded in the review; it can differ from \
                     the attachment target, which is usually an older branch anchor. Existing note content \
                     is preserved. This command does not push or synchronize notes.",
                )
                .arg(branch_arg())
                .arg(commit_arg())
                .group(target_group())
                .arg(
                    Arg::new("reviewed")
                        .long("reviewed")
                        .value_name("REV")
                        .help("Commit revision that was reviewed (defaults to HEAD)"),
                ),
        )
        .subcommand(
            Command::new("list")
                .about("Select a local note and show it as formatted Markdown")
                .long_about(
                    "List notes in a notes ref, ordered by the most recent note update first.\n\n\
                     In an interactive terminal this opens a selection prompt and renders the chosen note \
                     as formatted Markdown. When output is piped, when --plain is passed, or when no \
                     interactive terminal is available, it prints one '<short-hash>  <timestamp>  <title>' \
                     line per note instead.\n\n\
                     For project reasoning, run 'git flow recall' first.",
                )
                .arg(notes_ref_arg())
                .arg(
                    Arg::new("plain")
                        .long("plain")
                        .action(ArgAction::SetTrue)
                        .help("Print '<short-hash>  <timestamp>  <title>' lines without the interactive selector"),
                ),
        )
        .subcommand(
            Command::new("view")
                .about("Show a note for an object as formatted Markdown")
                .long_about(
                    "Show the note attached to an object (default HEAD) in a notes ref.\n\n\
                     In an interactive terminal the note is rendered as Markdown. When output is piped, \
                     when --raw is passed, or when an agent harness is detected, the exact note text is \
                     written unchanged.",
                )
                .arg(
                    Arg::new("object")
                        .value_name("OBJECT")
                        .default_value("HEAD")
                        .help("Object hash or revision whose note to show (defaults to HEAD)"),
                )
                .arg(notes_ref_arg())
                .arg(
                    Arg::new("raw")
                        .long("raw")
                        .action(ArgAction::SetTrue)
                        .help("Write the exact note text without Markdown rendering"),
                ),
        )
        .subcommand(
            Command::new("push")
                .about("Push refs/notes/commits to a remote")
                .long_about(REMOTE_ABOUT)
                .arg(remote_arg()),
        )
        .subcommand(
            Command::new("pull")
                .about("Fetch and merge refs/notes/commits from a remote")
                .long_about(REMOTE_ABOUT)
                .arg(remote_arg()),
        )
        .subcommand(
            Command::new("sync")
                .about("Pull refs/notes/commits and push the merged result")
                .long_about(REMOTE_ABOUT)
                .arg(remote_arg()),
        )
        .subcommand(Command::new("commit-hook").hide(true))
}

fn branch_arg() -> Arg {
    Arg::new("branch").long("branch").action(ArgAction::SetTrue).help("Attach to the current branch's note anchor")
}

fn commit_arg() -> Arg {
    Arg::new("commit").long("commit").value_name("REV").help("Attach to an explicit commit or revision")
}

fn target_group() -> ArgGroup {
    ArgGroup::new("target").args(["branch", "commit"]).required(true).multiple(false)
}

fn notes_ref_arg() -> Arg {
    Arg::new("ref")
        .long("ref")
        .value_name("REF")
        .default_value(DEFAULT_NOTES_REF)
        .help("Notes ref under refs/notes (short name or full refs/notes/... path)")
}

fn remote_arg() -> Arg {
    Arg::new("remote")
        .long("remote")
        .value_name("REMOTE")
        .help("Remote to use (defaults to git-flow's configured remote, or origin)")
}

pub(super) fn run(matches: &ArgMatches) -> Result<(), FlowError> {
    let directory =
        env::current_dir().map_err(|error| FlowError::git("determine current directory", error.to_string()))?;
    match matches.subcommand() {
        Some(("add", arguments)) => add::run(&directory, arguments),
        Some(("review", arguments)) => review::run(&directory, arguments),
        Some(("list", arguments)) => inspect::list(&directory, arguments),
        Some(("view", arguments)) => inspect::view(&directory, arguments),
        Some(("push", arguments)) => sync::push(&directory, arguments),
        Some(("pull", arguments)) => sync::pull(&directory, arguments),
        Some(("sync", arguments)) => sync::sync(&directory, arguments),
        Some(("commit-hook", _)) => {
            if let Some(reminder) = note_reminders::commit_hook_reminder() {
                println!("{reminder}");
            }
            Ok(())
        }
        None => print_help(),
        Some((name, _)) => Err(FlowError::InvalidInput(format!("unregistered notes command: {name}"))),
    }
}

fn print_help() -> Result<(), FlowError> {
    let mut command = command();
    command.print_help().map_err(|error| FlowError::git("print notes help", error.to_string()))?;
    println!();
    Ok(())
}

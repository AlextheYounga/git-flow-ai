use std::{
    fmt,
    io::{self, IsTerminal, Write},
    path::Path,
};

use clap::ArgMatches;
use inquire::{InquireError, Select};
use termimad::MadSkin;

use crate::{
    chronology::{format_optional_timestamp, newest_first},
    errors::FlowError,
    git::Repo,
    harness, reviews,
};

use super::DEFAULT_NOTES_REF;

const AGENT_TERMINAL_ERROR: &str = "interactive note selection requires a human terminal; \
    for project reasoning run 'git flow recall' first, or pass '--plain' to list notes non-interactively";

struct NoteEntry {
    object: String,
    updated_at: Option<i64>,
    title: String,
    markdown: String,
}

impl fmt::Display for NoteEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}  {}  {}",
            short_hash(&self.object),
            format_optional_timestamp(self.updated_at),
            self.title
        )
    }
}

pub(super) fn list(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let repo = open_repository(directory)?;
    let notes_ref = selected_notes_ref(&repo, arguments)?;
    let notes = repo.list_notes(&notes_ref).map_err(FlowError::External)?;
    if notes.is_empty() {
        println!("No notes found.");
        return Ok(());
    }
    let updated = repo.note_update_times(&notes_ref).map_err(FlowError::External)?;
    let mut entries: Vec<NoteEntry> = notes
        .into_iter()
        .map(|(object, markdown)| NoteEntry {
            title: note_title(&markdown),
            updated_at: updated.get(&object).copied(),
            object,
            markdown,
        })
        .collect();
    newest_first(&mut entries, |entry| entry.updated_at, |left, right| left.object.cmp(&right.object));

    let plain = arguments.get_flag("plain");
    let interactive = !plain && io::stdin().is_terminal() && io::stdout().is_terminal();
    if !interactive {
        for entry in &entries {
            println!("{entry}");
        }
        return Ok(());
    }
    if harness::agent_detected() {
        return Err(FlowError::InvalidInput(AGENT_TERMINAL_ERROR.to_owned()));
    }

    let selected = match Select::new("Select note:", entries).prompt() {
        Ok(entry) => entry,
        Err(InquireError::OperationCanceled | InquireError::OperationInterrupted) => return Ok(()),
        Err(error) => {
            return Err(FlowError::External(format!("select note from {notes_ref}: {error}")));
        }
    };
    render_markdown(&selected.markdown)
}

pub(super) fn view(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let repo = open_repository(directory)?;
    let notes_ref = selected_notes_ref(&repo, arguments)?;
    let object = arguments.get_one::<String>("object").map_or("HEAD", String::as_str);
    let raw = arguments.get_flag("raw");
    let bytes = repo
        .note_bytes(&notes_ref, object)
        .map_err(|error| FlowError::External(format!("show note for {object}: {error}")))?;

    if raw || !io::stdout().is_terminal() || harness::agent_detected() {
        return write_raw(&bytes);
    }
    let markdown = String::from_utf8(bytes)
        .map_err(|_| FlowError::External(format!("show note for {object}: note is not valid UTF-8")))?;
    render_markdown(&markdown)
}

fn open_repository(directory: &Path) -> Result<Repo, FlowError> {
    Repo::open(directory).map_err(|error| FlowError::git("open repository", error))
}

fn selected_notes_ref(repo: &Repo, arguments: &ArgMatches) -> Result<String, FlowError> {
    let input = arguments.get_one::<String>("ref").map_or(DEFAULT_NOTES_REF, String::as_str);
    repo.full_notes_ref(input).map_err(FlowError::InvalidInput)
}

fn render_markdown(markdown: &str) -> Result<(), FlowError> {
    let skin = MadSkin::default();
    print!("{}", skin.term_text(markdown));
    io::stdout().flush().map_err(|error| FlowError::git("write note output", error.to_string()))
}

fn write_raw(bytes: &[u8]) -> Result<(), FlowError> {
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(bytes)
        .and_then(|()| stdout.flush())
        .map_err(|error| FlowError::git("write note output", error.to_string()))
}

fn short_hash(hash: &str) -> &str {
    &hash[..hash.len().min(7)]
}

fn note_title(markdown: &str) -> String {
    let first =
        markdown.lines().map(str::trim).find(|line| !line.is_empty() && *line != reviews::REVIEW_MARKER).unwrap_or("");
    let heading = first.trim_start_matches('#').trim_end_matches('#').trim();
    let title = if heading.is_empty() { first } else { heading };
    if title.is_empty() {
        return "(empty note)".to_owned();
    }

    let mut characters = title.chars();
    let mut summary: String = characters.by_ref().take(72).collect();
    if characters.next().is_some() {
        summary.push('…');
    }
    summary
}

use std::path::Path;

use clap::ArgMatches;

use crate::{
    errors::FlowError,
    git::{COMMIT_NOTES_REF, Repo},
    recall::ContextKind,
};

use super::{input, target};

pub(super) fn run(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let repo = Repo::open(directory).map_err(|error| FlowError::git("open repository", error))?;
    let (target, branch) = target::resolve(&repo, arguments)?;
    let content = resolve_content(arguments)?;
    repo.append_note(COMMIT_NOTES_REF, &target, &content).map_err(FlowError::External)?;

    match branch {
        Some(branch) => println!("Added note to {target} for branch '{branch}'."),
        None => println!("Added note to {target}."),
    }
    Ok(())
}

fn resolve_content(arguments: &ArgMatches) -> Result<String, FlowError> {
    if let Some(kind) = arguments.get_one::<ContextKind>("kind") {
        let message = arguments
            .get_one::<String>("message")
            .ok_or_else(|| FlowError::InvalidInput("--kind requires --message".to_owned()))?
            .trim();
        if message.is_empty() {
            return Err(FlowError::InvalidInput("note message cannot be empty".to_owned()));
        }
        return Ok(format!("{}: {message}\n", kind.as_str()));
    }

    let content = input::read_stdin()?;
    if content.trim().is_empty() {
        return Err(FlowError::InvalidInput(
            "note content cannot be empty; pipe Markdown on stdin or pass '--kind' and '--message'".to_owned(),
        ));
    }
    Ok(content)
}

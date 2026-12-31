use std::{
    io::{self, Read},
    path::Path,
};

use clap::ArgMatches;

use crate::{
    errors::FlowError,
    git::{COMMIT_NOTES_REF, Repo},
    recall::ContextKind,
};

pub(super) fn run(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let repo = Repo::open(directory).map_err(|error| FlowError::git("open repository", error))?;
    let (target, branch) = resolve_target(&repo, arguments)?;
    let content = resolve_content(arguments)?;
    repo.append_note(COMMIT_NOTES_REF, &target, &content).map_err(FlowError::External)?;

    match branch {
        Some(branch) => println!("Added note to {target} for branch '{branch}'."),
        None => println!("Added note to {target}."),
    }
    Ok(())
}

fn resolve_target(repo: &Repo, arguments: &ArgMatches) -> Result<(String, Option<String>), FlowError> {
    if arguments.get_flag("branch") {
        let branch = repo
            .current_branch()
            .map_err(|error| FlowError::git("determine current branch", error))?
            .filter(|branch| branch != "HEAD")
            .ok_or_else(|| {
                FlowError::InvalidInput(
                    "cannot add a branch note without a checked-out branch; pass '--commit <REV>' instead".to_owned(),
                )
            })?;
        let anchor = repo
            .branch_note_anchor(&branch)
            .map_err(|error| FlowError::git("find branch note anchor", error))?
            .ok_or_else(|| {
                FlowError::InvalidInput(format!(
                    "no note anchor found for branch '{branch}'; start the branch with a note anchor or pass '--commit <REV>'"
                ))
            })?;
        return Ok((anchor, Some(branch)));
    }

    let revision = arguments
        .get_one::<String>("commit")
        .ok_or_else(|| FlowError::InvalidInput("supply '--branch' or '--commit <REV>'".to_owned()))?;
    let target =
        repo.commit_id(revision).map_err(|error| FlowError::git(format!("resolve commit '{revision}'"), error))?;
    Ok((target, None))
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

    let mut content = String::new();
    io::stdin()
        .lock()
        .read_to_string(&mut content)
        .map_err(|error| FlowError::git("read note content from stdin", error.to_string()))?;
    if content.trim().is_empty() {
        return Err(FlowError::InvalidInput(
            "note content cannot be empty; pipe Markdown on stdin or pass '--kind' and '--message'".to_owned(),
        ));
    }
    Ok(content)
}

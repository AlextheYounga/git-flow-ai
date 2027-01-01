use clap::ArgMatches;

use crate::{errors::FlowError, git::Repo};

pub(super) fn resolve(repo: &Repo, arguments: &ArgMatches) -> Result<(String, Option<String>), FlowError> {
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

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use clap::ArgMatches;

use crate::{
    chronology::format_timestamp,
    errors::FlowError,
    git::{COMMIT_NOTES_REF, Repo},
    reviews,
};

use super::{input, target};

pub(super) fn run(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let repo = Repo::open(directory).map_err(|error| FlowError::git("open repository", error))?;
    let (target, branch) = target::resolve(&repo, arguments)?;
    let reviewed_revision = arguments.get_one::<String>("reviewed").map_or("HEAD", String::as_str);
    let reviewed = repo
        .commit_id(reviewed_revision)
        .map_err(|error| FlowError::git(format!("resolve reviewed commit '{reviewed_revision}'"), error))?;
    let body = input::read_stdin()?;
    if body.trim().is_empty() {
        return Err(FlowError::InvalidInput("review content cannot be empty; pipe Markdown on stdin".to_owned()));
    }
    if reviews::contains_marker(&body) {
        return Err(FlowError::InvalidInput(format!(
            "review content cannot contain the reserved marker line '{}'",
            reviews::REVIEW_MARKER
        )));
    }

    let recorded_at = recorded_at()?;
    let record = reviews::format_record(&reviewed, &recorded_at, &body);
    repo.append_note(COMMIT_NOTES_REF, &target, &record).map_err(FlowError::External)?;

    match branch {
        Some(branch) => println!("Added review note to {target} for branch '{branch}', reviewing {reviewed}."),
        None => println!("Added review note to {target}, reviewing {reviewed}."),
    }
    Ok(())
}

fn recorded_at() -> Result<String, FlowError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| FlowError::External(format!("read current time: {error}")))?;
    let seconds = i64::try_from(elapsed.as_secs())
        .map_err(|_| FlowError::External("current time is outside the supported range".to_owned()))?;
    Ok(format_timestamp(seconds))
}

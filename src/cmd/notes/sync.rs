use std::path::Path;

use clap::ArgMatches;

use crate::{
    config,
    errors::FlowError,
    git::{COMMIT_NOTES_REF, Repo},
};

pub(super) fn push(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let (repo, remote) = open_with_remote(directory, arguments, "push notes")?;
    let pushed = repo
        .push_note_ref(&remote, COMMIT_NOTES_REF)
        .map_err(FlowError::External)?;
    if pushed {
        println!("Pushed {COMMIT_NOTES_REF} to {remote}.");
    } else {
        println!("No local notes ref {COMMIT_NOTES_REF}; nothing to push.");
    }
    Ok(())
}

pub(super) fn pull(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let (repo, remote) = open_with_remote(directory, arguments, "pull notes")?;
    let fetched = repo
        .fetch_note_ref(&remote, COMMIT_NOTES_REF)
        .map_err(FlowError::External)?;
    if fetched {
        println!("Pulled {COMMIT_NOTES_REF} from {remote}.");
    } else {
        println!("No notes ref {COMMIT_NOTES_REF} on remote {remote}; nothing to pull.");
    }
    Ok(())
}

pub(super) fn sync(directory: &Path, arguments: &ArgMatches) -> Result<(), FlowError> {
    let (repo, remote) = open_with_remote(directory, arguments, "sync notes")?;
    let fetched = repo
        .fetch_note_ref(&remote, COMMIT_NOTES_REF)
        .map_err(FlowError::External)?;
    let pushed = repo
        .push_note_ref(&remote, COMMIT_NOTES_REF)
        .map_err(FlowError::External)?;
    match (fetched, pushed) {
        (false, false) => println!("No notes ref {COMMIT_NOTES_REF} to sync with {remote}."),
        (false, true) => println!("Pushed {COMMIT_NOTES_REF} to {remote}."),
        (true, false) => {
            println!("Pulled {COMMIT_NOTES_REF} from {remote}; no local notes ref to push.");
        }
        (true, true) => println!("Synced {COMMIT_NOTES_REF} with {remote}."),
    }
    Ok(())
}

fn open_with_remote(
    directory: &Path,
    arguments: &ArgMatches,
    operation: &str,
) -> Result<(Repo, String), FlowError> {
    let repo = Repo::open(directory).map_err(|error| FlowError::git("open repository", error))?;
    let remote = match arguments.get_one::<String>("remote") {
        Some(remote) => remote.clone(),
        None => {
            let config = config::load_config(directory)
                .map_err(|error| FlowError::git("load configuration", error))?;
            config.remote
        }
    };
    if !repo
        .remote_exists(&remote)
        .map_err(|error| FlowError::git("check configured remote", error))?
    {
        return Err(FlowError::RemoteNotConfigured {
            remote,
            operation: operation.to_owned(),
        });
    }
    Ok((repo, remote))
}

use std::{
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::git::{Repo, output_detail};

use super::{MESSAGES_BRANCH, MESSAGES_REF, commit_tree, empty_tree, trunk_tip};

static NEXT_TEMP_REF: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SyncOutcome {
    NoMessages,
    UpToDate,
    Pulled,
    Pushed,
    Synced { merged: bool },
}

pub(crate) fn sync(repo: &Repo, remote: &str) -> Result<SyncOutcome, String> {
    let mut merged = false;
    let mut last_error = String::new();
    for _ in 0..6 {
        let local = trunk_tip(repo)?;
        let remote_tip = fetch_remote_tip(repo, remote)?;
        let Some(local_tip) = local else {
            if let Some(remote_tip) = remote_tip {
                set_local_tip(repo, &remote_tip, None)?;
                return Ok(SyncOutcome::Pulled);
            }
            return Ok(SyncOutcome::NoMessages);
        };
        let Some(remote_tip) = remote_tip else {
            match push_trunk(repo, remote) {
                Ok(()) => {
                    return Ok(if merged { SyncOutcome::Synced { merged: true } } else { SyncOutcome::Pushed });
                }
                Err(error) => {
                    last_error = error;
                    continue;
                }
            }
        };
        if local_tip == remote_tip {
            return Ok(if merged { SyncOutcome::Synced { merged: true } } else { SyncOutcome::UpToDate });
        }
        if repo.is_ancestor(&local_tip, &remote_tip).map_err(|error| format!("compare message histories: {error}"))? {
            set_local_tip(repo, &remote_tip, Some(&local_tip))?;
            return Ok(SyncOutcome::Pulled);
        }
        if repo.is_ancestor(&remote_tip, &local_tip).map_err(|error| format!("compare message histories: {error}"))? {
            match push_trunk(repo, remote) {
                Ok(()) => {
                    return Ok(if merged { SyncOutcome::Synced { merged: true } } else { SyncOutcome::Pushed });
                }
                Err(error) => {
                    last_error = error;
                    continue;
                }
            }
        }
        let tree = empty_tree(repo)?;
        let merge = commit_tree(repo, &tree, &[&local_tip, &remote_tip], "Merge message trunk\n")?;
        set_local_tip(repo, &merge, Some(&local_tip))?;
        merged = true;
        match push_trunk(repo, remote) {
            Ok(()) => return Ok(SyncOutcome::Synced { merged: true }),
            Err(error) => last_error = error,
        }
    }
    if last_error.is_empty() {
        Err(format!("synchronize message trunk with '{remote}': retry limit reached; local messages were kept"))
    } else {
        Err(format!("synchronize message trunk with '{remote}': {last_error}; local messages were kept"))
    }
}

fn fetch_remote_tip(repo: &Repo, remote: &str) -> Result<Option<String>, String> {
    if !repo
        .remote_branch_exists(remote, MESSAGES_BRANCH)
        .map_err(|error| format!("check remote message trunk: {error}"))?
    {
        return Ok(None);
    }

    let ref_id = NEXT_TEMP_REF.fetch_add(1, Ordering::Relaxed);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("allocate message sync ref: {error}"))?
        .as_nanos();
    let temporary_ref = format!("refs/git-flow/messages-sync/{}-{timestamp}-{ref_id}", process::id());
    let refspec = format!("+refs/heads/{MESSAGES_BRANCH}:{temporary_ref}");
    let output = repo
        .output(["fetch", "--no-tags", "--", remote, refspec.as_str()])
        .map_err(|error| format!("fetch message trunk: {error}"))?;
    if !output.status.success() {
        cleanup_ref(repo, &temporary_ref);
        return Err(format!("fetch message trunk from '{remote}': {}", output_detail(&output)));
    }
    let revision = format!("{temporary_ref}^{{commit}}");
    let output = repo
        .output(["rev-parse", "--verify", "--quiet", &revision])
        .map_err(|error| format!("resolve fetched message trunk: {error}"))?;
    let tip = if output.status.success() {
        let tip = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        (!tip.is_empty()).then_some(tip)
    } else {
        None
    };
    cleanup_ref(repo, &temporary_ref);
    tip.map(Some).ok_or_else(|| "fetched remote message trunk did not resolve to a commit".to_owned())
}

fn cleanup_ref(repo: &Repo, reference: &str) {
    let _ = repo.output(["update-ref", "-d", reference]);
}

fn set_local_tip(repo: &Repo, new_tip: &str, old_tip: Option<&str>) -> Result<(), String> {
    let mut args = vec!["update-ref".to_owned(), MESSAGES_REF.to_owned(), new_tip.to_owned()];
    if let Some(old_tip) = old_tip {
        args.push(old_tip.to_owned());
    }
    let output = repo.output(args).map_err(|error| format!("update message trunk: {error}"))?;
    if output.status.success() { Ok(()) } else { Err(format!("update message trunk: {}", output_detail(&output))) }
}

fn push_trunk(repo: &Repo, remote: &str) -> Result<(), String> {
    let refspec = format!("{MESSAGES_REF}:{MESSAGES_REF}");
    let output = repo
        .output(["push", "--", remote, refspec.as_str()])
        .map_err(|error| format!("push message trunk: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("push message trunk to '{remote}': {}", output_detail(&output)))
    }
}

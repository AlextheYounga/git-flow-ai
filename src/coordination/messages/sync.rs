use crate::git::{Repo, output_detail};

use super::{EXTERNAL_NOTES_REF, LOCAL_NOTES_REF};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PullOutcome {
    NoRemoteRef,
    UpToDate,
    Pulled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PushOutcome {
    NoLocalRef,
    Pushed,
}

pub(crate) fn fetch_external(repo: &Repo, remote: &str) -> Result<PullOutcome, String> {
    let before = ref_tip(repo, EXTERNAL_NOTES_REF)?;
    let fetched = repo.fetch_note_ref_with_strategy(remote, EXTERNAL_NOTES_REF, "cat_sort_uniq")?;
    if !fetched {
        return Ok(PullOutcome::NoRemoteRef);
    }
    let after = ref_tip(repo, EXTERNAL_NOTES_REF)?;
    if before == after { Ok(PullOutcome::UpToDate) } else { Ok(PullOutcome::Pulled) }
}

pub(crate) fn push_external(repo: &Repo, remote: &str) -> Result<PushOutcome, String> {
    if !repo.ref_exists(EXTERNAL_NOTES_REF).map_err(|error| format!("check external message notes: {error}"))? {
        return Ok(PushOutcome::NoLocalRef);
    }
    let refspec = format!("{EXTERNAL_NOTES_REF}:{EXTERNAL_NOTES_REF}");
    let output = repo.output(["push", "--", remote, &refspec])?;
    if output.status.success() {
        Ok(PushOutcome::Pushed)
    } else {
        Err(format!(
            "push external message notes: {} (run 'git flow messages pull' to merge remote external messages first)",
            output_detail(&output)
        ))
    }
}

pub(crate) fn guard_local_push(input: &str) -> Result<(), String> {
    for line in input.lines() {
        let mut fields = line.split_whitespace();
        let local_ref = fields.next().unwrap_or_default();
        let _local_sha = fields.next();
        let remote_ref = fields.next().unwrap_or_default();
        if local_ref == LOCAL_NOTES_REF || remote_ref == LOCAL_NOTES_REF {
            return Err(format!(
                "refusing to push local coordination messages ref '{LOCAL_NOTES_REF}'. \
                 Internal messages stay local; mark messages with --external and publish \
                 {EXTERNAL_NOTES_REF} with 'git flow messages push'. This local guard can be bypassed \
                 with 'git push --no-verify'."
            ));
        }
    }
    Ok(())
}

fn ref_tip(repo: &Repo, notes_ref: &str) -> Result<Option<String>, String> {
    if !repo.ref_exists(notes_ref)? {
        return Ok(None);
    }
    let output = repo.output(["rev-parse", "--verify", notes_ref])?;
    if output.status.success() {
        Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()))
    } else {
        Err(format!("resolve message notes ref {notes_ref}: {}", output_detail(&output)))
    }
}

use std::collections::BTreeSet;

use crate::{git::Repo, provenance};

use super::{MessageRecord, NOTES_REFS, store::with_lock};

pub(crate) fn capture_branch(repo: &Repo, parent: &str, branch: &str) -> Vec<String> {
    let mut noted = BTreeSet::new();
    for notes_ref in NOTES_REFS {
        let Ok(exists) = repo.ref_exists(notes_ref) else {
            continue;
        };
        if !exists {
            continue;
        }
        let Ok(objects) = repo.note_objects(notes_ref) else {
            continue;
        };
        noted.extend(objects.into_keys());
    }
    if noted.is_empty() {
        return Vec::new();
    }
    let Ok(commits) = provenance::list_commits(repo, &format!("{parent}..{branch}")) else {
        return Vec::new();
    };
    commits.into_iter().filter(|commit| noted.contains(&commit.id)).map(|commit| commit.id).collect()
}

pub(crate) fn map_rebased(repo: &Repo, old_commits: &[String], parent: &str, branch: &str) -> Result<usize, String> {
    if old_commits.is_empty() {
        return Ok(0);
    }
    with_lock(repo, || {
        let mut mapped = 0;
        for notes_ref in NOTES_REFS {
            if !repo.ref_exists(notes_ref).map_err(|error| format!("check message notes {notes_ref}: {error}"))? {
                continue;
            }
            mapped += provenance::map_rebased::<MessageRecord>(repo, notes_ref, old_commits, parent, branch)?;
        }
        Ok(mapped)
    })
}

pub(crate) fn consolidate_onto(repo: &Repo, destination: &str, sources: &[String]) -> Result<bool, String> {
    if sources.is_empty() {
        return Ok(false);
    }
    with_lock(repo, || {
        let mut changed = false;
        for notes_ref in NOTES_REFS {
            if !repo.ref_exists(notes_ref).map_err(|error| format!("check message notes {notes_ref}: {error}"))? {
                continue;
            }
            changed |= provenance::consolidate_onto::<MessageRecord>(repo, notes_ref, destination, sources)?;
        }
        Ok(changed)
    })
}

pub(crate) fn retarget_branch(repo: &Repo, old_branch: &str, new_branch: &str) -> Result<usize, String> {
    if old_branch == new_branch {
        return Ok(0);
    }
    with_lock(repo, || {
        let mut changed = 0;
        for notes_ref in NOTES_REFS {
            if !repo.ref_exists(notes_ref).map_err(|error| format!("check message notes {notes_ref}: {error}"))? {
                continue;
            }
            for (commit, text) in repo.list_notes(notes_ref)? {
                let mut records = provenance::parse_records::<MessageRecord>(&text);
                let mut note_changed = false;
                for record in &mut records {
                    if let MessageRecord::Message { branch, .. } = record
                        && branch == old_branch
                    {
                        *branch = new_branch.to_owned();
                        note_changed = true;
                        changed += 1;
                    }
                }
                if note_changed {
                    let encoded = provenance::encode_records(&records)?;
                    repo.write_note(notes_ref, &commit, &encoded)?;
                }
            }
        }
        Ok(changed)
    })
}

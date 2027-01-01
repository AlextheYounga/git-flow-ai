use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
};

use crate::{
    chronology::newest_first,
    git::{Repo, output_detail},
    provenance,
};

use super::{EXTERNAL_NOTES_REF, Handling, LOCAL_NOTES_REF, Message, MessageRecord};

pub(super) struct LoadedNote {
    pub(super) commit: String,
    pub(super) external: bool,
    pub(super) records: Vec<MessageRecord>,
}

pub(super) fn with_lock<T>(repo: &Repo, operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let directory = repo.common_git_dir()?.join("gitflow");
    fs::create_dir_all(&directory).map_err(|error| format!("create message lock directory: {error}"))?;
    let path = directory.join("messages.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| format!("open message lock {}: {error}", path.display()))?;
    File::lock(&file).map_err(|error| format!("lock message notes: {error}"))?;
    let result = operation();
    let _ = File::unlock(&file);
    result
}

pub(super) fn append_records(
    repo: &Repo,
    notes_ref: &str,
    commit: &str,
    records: &[MessageRecord],
) -> Result<(), String> {
    with_lock(repo, || {
        provenance::persist_records::<MessageRecord>(repo, notes_ref, commit, records)?;
        Ok(())
    })
}

pub(super) fn branch_commit(repo: &Repo, branch: &str) -> Result<String, String> {
    if repo.branch_exists(branch).map_err(|error| format!("check branch '{branch}': {error}"))? {
        return repo.commit_id(&format!("refs/heads/{branch}"));
    }
    let output = repo
        .output(["for-each-ref", "--format=%(refname)", "refs/remotes"])
        .map_err(|error| format!("list remote-tracking branches: {error}"))?;
    if !output.status.success() {
        return Err(format!("list remote-tracking branches: {}", output_detail(&output)));
    }
    let prefix = "refs/remotes/";
    let candidates = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix(prefix)?;
            let (_, name) = rest.split_once('/')?;
            (name == branch).then(|| line.to_owned())
        })
        .collect::<Vec<_>>();
    match candidates.as_slice() {
        [candidate] => repo.commit_id(candidate),
        [] => Err(format!("branch '{branch}' not found locally; fetch it first")),
        _ => Err(format!("branch '{branch}' matches multiple remote-tracking branches: {}", candidates.join(", "))),
    }
}

pub(super) fn load_all_notes(repo: &Repo) -> Result<Vec<LoadedNote>, String> {
    let mut loaded = Vec::new();
    for (notes_ref, external) in [(LOCAL_NOTES_REF, false), (EXTERNAL_NOTES_REF, true)] {
        if !repo.ref_exists(notes_ref).map_err(|error| format!("check message notes {notes_ref}: {error}"))? {
            continue;
        }
        let notes = repo.list_notes(notes_ref)?;
        for (commit, text) in notes {
            let records = provenance::parse_records::<MessageRecord>(&text);
            if !records.is_empty() {
                loaded.push(LoadedNote { commit, external, records });
            }
        }
    }
    Ok(loaded)
}

pub(super) fn messages_for_branch(repo: &Repo, branch: &str) -> Result<Vec<Message>, String> {
    if !repo.branch_exists(branch).map_err(|error| format!("check branch '{branch}': {error}"))? {
        return Err(format!("local branch '{branch}' does not exist"));
    }
    let loaded = load_all_notes(repo)?;
    let mut handled = BTreeMap::new();
    for note in &loaded {
        for record in &note.records {
            if let MessageRecord::Handled { id, message_id, by, action, at, reply_id } = record {
                let current = (at.to_owned(), id.clone(), by.clone(), action.clone(), reply_id.clone());
                handled.entry(message_id.clone()).or_insert(current);
            }
        }
    }

    let mut reachable = BTreeMap::new();
    let mut messages = BTreeMap::new();
    for note in loaded {
        let candidates = note
            .records
            .into_iter()
            .filter_map(|record| match record {
                MessageRecord::Message { id, branch: target, from, sender_branch, body, created_at, in_reply_to }
                    if target == branch =>
                {
                    Some(Message {
                        id,
                        branch: target,
                        from,
                        sender_branch,
                        body,
                        created_at,
                        in_reply_to,
                        commit: note.commit.clone(),
                        external: note.external,
                        handled: None,
                    })
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            continue;
        }
        let is_reachable = match reachable.get(&note.commit) {
            Some(is_reachable) => *is_reachable,
            None => {
                let value = commit_reachable(repo, &note.commit, branch)?;
                reachable.insert(note.commit.clone(), value);
                value
            }
        };
        if !is_reachable {
            continue;
        }
        for mut message in candidates {
            message.handled = handled.get(&message.id).map(|(at, _, by, action, reply_id)| Handling {
                by: by.clone(),
                action: action.clone(),
                at: *at,
                reply_id: reply_id.clone(),
            });
            messages.entry(message.id.clone()).or_insert(message);
        }
    }
    let mut messages = messages.into_values().collect::<Vec<_>>();
    newest_first(&mut messages, |message| Some(message.created_at), |left, right| left.id.cmp(&right.id));
    Ok(messages)
}

fn commit_reachable(repo: &Repo, commit: &str, branch: &str) -> Result<bool, String> {
    let exists = repo
        .output(["cat-file", "-e", &format!("{commit}^{{commit}}")])
        .map_err(|error| format!("check message commit {commit}: {error}"))?;
    if !exists.status.success() {
        return Ok(false);
    }
    repo.is_ancestor(commit, &format!("refs/heads/{branch}"))
}

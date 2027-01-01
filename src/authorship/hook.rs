use std::{
    env, fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    coordination::agents,
    git::{self, ConfigScope, Repo},
    git_hooks, opencode, provenance,
};

use super::{
    AUTHORSHIP_MODEL_KEY, AUTHORSHIP_NOTES_REF, AuthorRecord, AuthorshipMode, SKIP_HOOK_ENV, append_model_trailers,
    author_trailer, is_release_bump_subject, mode, split_model_name,
};

pub(crate) fn install(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    let executable = env::current_exe().map_err(|error| format!("resolve git-flow executable: {error}"))?;
    for spec in &git_hooks::AUTHORSHIP_HOOKS {
        git_hooks::install_hook(&hooks_dir, spec, &executable)?;
    }
    Ok(())
}

pub(crate) fn apply_commit_msg_hook(message_file: &Path) -> Result<(), String> {
    if env::var_os(SKIP_HOOK_ENV).is_some() {
        return Ok(());
    }
    let repo = Repo::open(Path::new("."))?;
    if mode(&repo) != AuthorshipMode::Coauthor {
        return Ok(());
    }
    let message = fs::read_to_string(message_file)
        .map_err(|error| format!("read commit message {}: {error}", message_file.display()))?;
    if message.lines().next().is_some_and(is_release_bump_subject) {
        return Ok(());
    }
    let Some(author) = current_author(&repo, "commit-msg") else {
        return Ok(());
    };
    let Some(trailer) = author_trailer(&author) else {
        return Ok(());
    };
    let updated = append_model_trailers(&repo, &message, &[trailer])?;
    if updated != message {
        fs::write(message_file, updated)
            .map_err(|error| format!("write commit message {}: {error}", message_file.display()))?;
    }
    Ok(())
}

/// Record commit-level authorship for the commit just created. Notes mode stores
/// model records in the local-only `refs/notes/authorship` ref, using only a
/// participant report matched to the caller's session environment. Coauthor and
/// none modes are handled elsewhere or stay unattributed.
pub(crate) fn record_commit_hook() -> Result<(), String> {
    if env::var_os(SKIP_HOOK_ENV).is_some() {
        return Ok(());
    }
    let repo = Repo::open(Path::new("."))?;
    if mode(&repo) != AuthorshipMode::Notes {
        return Ok(());
    }
    let output = repo
        .output(["rev-list", "--parents", "-n", "1", "HEAD"])
        .map_err(|error| format!("read commit parents: {error}"))?;
    if !output.status.success() {
        return Ok(());
    }
    let line = String::from_utf8_lossy(&output.stdout);
    let fields: Vec<&str> = line.split_whitespace().collect();
    let Some(commit) = fields.first().copied() else {
        return Ok(());
    };
    if fields.len() > 2 {
        return Ok(());
    }
    let message = provenance::commit_message(&repo, commit).unwrap_or_default();
    let subject = message.lines().next().unwrap_or_default();
    if is_release_bump_subject(subject.trim()) {
        return Ok(());
    }
    let Some(author) = current_author(&repo, commit) else {
        return Ok(());
    };
    provenance::persist_records(&repo, AUTHORSHIP_NOTES_REF, commit, &[author]).map(|_| ())
}

fn current_author(repo: &Repo, key: &str) -> Option<AuthorRecord> {
    if let Some((model_value, agent, session_id)) = agents::registered_model(repo)
        && let Some(mut author) = author_from_model(&model_value, agent.as_deref(), session_id.as_deref())
    {
        author.message_id = format!("git-flow:agent:{key}");
        return Some(author);
    }
    if let Some(model_value) = configured_model(repo)
        && let Some(mut author) = author_from_model(&model_value, None, None)
    {
        author.message_id = format!("git-flow:model:{key}");
        return Some(author);
    }
    opencode::active_author(repo, now_ms())
}

fn configured_model(repo: &Repo) -> Option<String> {
    let read = |scope: &ConfigScope| {
        git::read_config(repo.work_tree(), AUTHORSHIP_MODEL_KEY, scope)
            .ok()
            .flatten()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    read(&ConfigScope::Default).or_else(|| {
        let shared_path = repo.work_tree().join(".gitflow");
        shared_path.is_file().then(|| read(&ConfigScope::File(shared_path))).flatten()
    })
}

fn author_from_model(model: &str, agent: Option<&str>, session_id: Option<&str>) -> Option<AuthorRecord> {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (provider, model) = split_model_name(trimmed);
    Some(AuthorRecord {
        harness: "git-flow".to_owned(),
        session_id: session_id.unwrap_or_default().to_owned(),
        message_id: String::new(),
        time: now_ms(),
        provider,
        model,
        variant: String::new(),
        agent: agent.unwrap_or_default().to_owned(),
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

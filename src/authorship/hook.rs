use std::{
    env, fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    coordination::agents,
    git::{self, ConfigScope, Repo},
    opencode, provenance,
};

use super::{
    AUTHORSHIP_MODEL_KEY, AUTHORSHIP_NOTES_REF, AuthorRecord, AuthorshipMode, SKIP_HOOK_ENV, append_model_trailers,
    author_trailer, is_release_bump_subject, mode, split_model_name,
};

const HOOK_MARKER: &str = "# git-flow authorship hook";
const COMMIT_MSG_BACKUP: &str = "commit-msg.pre-git-flow";
const POST_COMMIT_BACKUP: &str = "post-commit.pre-git-flow";
const PRE_PUSH_BACKUP: &str = "pre-push.pre-git-flow";

pub(crate) fn install(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    let executable = env::current_exe().map_err(|error| format!("resolve git-flow executable: {error}"))?;
    install_hook(&hooks_dir, "commit-msg", COMMIT_MSG_BACKUP, &commit_msg_script(&executable))?;
    install_hook(&hooks_dir, "post-commit", POST_COMMIT_BACKUP, &post_commit_script(&executable))?;
    install_hook(&hooks_dir, "pre-push", PRE_PUSH_BACKUP, &pre_push_script(&executable))?;
    Ok(())
}

fn install_hook(hooks_dir: &Path, name: &str, backup_name: &str, script: &str) -> Result<(), String> {
    fs::create_dir_all(hooks_dir).map_err(|error| format!("create hooks directory: {error}"))?;
    let hook_path = hooks_dir.join(name);
    if hook_path.exists() {
        let existing = fs::read_to_string(&hook_path).unwrap_or_default();
        if !existing.contains(HOOK_MARKER) {
            let backup = hooks_dir.join(backup_name);
            if backup.exists() {
                return Err(format!("cannot preserve existing {name} hook: {} already exists", backup.display()));
            }
            fs::rename(&hook_path, &backup).map_err(|error| format!("preserve existing {name} hook: {error}"))?;
        }
    }
    fs::write(&hook_path, script).map_err(|error| format!("write {name} hook: {error}"))?;
    set_executable(&hook_path)
}

fn commit_msg_script(executable: &Path) -> String {
    let executable = shell_quote(&executable.to_string_lossy());
    format!(
        "#!/bin/sh\n\
         {HOOK_MARKER}\n\
         original=\"$(dirname \"$0\")/{COMMIT_MSG_BACKUP}\"\n\
         if [ -x \"$original\" ]; then\n\
           \"$original\" \"$@\" || exit $?\n\
         fi\n\
         {executable} authorship hook \"$1\" >/dev/null 2>&1 || true\n\
         {executable} notes commit-hook 2>/dev/null || true\n\
         {executable} messages notice 2>/dev/null || true\n"
    )
}

fn post_commit_script(executable: &Path) -> String {
    let executable = shell_quote(&executable.to_string_lossy());
    format!(
        "#!/bin/sh\n\
         {HOOK_MARKER}\n\
         original=\"$(dirname \"$0\")/{POST_COMMIT_BACKUP}\"\n\
         if [ -x \"$original\" ]; then\n\
           \"$original\" \"$@\" || exit $?\n\
         fi\n\
         {executable} authorship post-commit 2>/dev/null || true\n"
    )
}

fn pre_push_script(executable: &Path) -> String {
    let executable = shell_quote(&executable.to_string_lossy());
    format!(
        "#!/bin/sh\n\
         {HOOK_MARKER}\n\
         original=\"$(dirname \"$0\")/{PRE_PUSH_BACKUP}\"\n\
         input=\"${{TMPDIR:-/tmp}}/git-flow-pre-push.$$\"\n\
         trap 'rm -f \"$input\"' EXIT HUP INT TERM\n\
         cat > \"$input\"\n\
         if [ -x \"$original\" ]; then\n\
           \"$original\" \"$@\" < \"$input\" || exit $?\n\
         fi\n\
         {executable} messages pre-push < \"$input\"\n"
    )
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn set_executable(path: &Path) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|error| format!("inspect hook: {error}"))?;
    let mut permissions = metadata.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o111);
    }
    fs::set_permissions(path, permissions).map_err(|error| format!("make hook executable: {error}"))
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

use std::{
    env, fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{git::Repo, opencode};

use super::{AuthorshipMode, SKIP_HOOK_ENV, append_model_trailers, author_trailer, is_release_bump_subject, mode};

const HOOK_MARKER: &str = "# git-flow authorship hook";
const BACKUP_NAME: &str = "commit-msg.pre-git-flow";

pub(crate) fn install(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    fs::create_dir_all(&hooks_dir).map_err(|error| format!("create hooks directory: {error}"))?;
    let hook_path = hooks_dir.join("commit-msg");
    if hook_path.exists() {
        let existing = fs::read_to_string(&hook_path).unwrap_or_default();
        if !existing.contains(HOOK_MARKER) {
            let backup = hooks_dir.join(BACKUP_NAME);
            if backup.exists() {
                return Err(format!("cannot preserve existing commit-msg hook: {} already exists", backup.display()));
            }
            fs::rename(&hook_path, &backup).map_err(|error| format!("preserve existing commit-msg hook: {error}"))?;
        }
    }
    let executable = env::current_exe().map_err(|error| format!("resolve git-flow executable: {error}"))?;
    let script = hook_script(&executable);
    fs::write(&hook_path, script).map_err(|error| format!("write commit-msg hook: {error}"))?;
    set_executable(&hook_path)?;
    Ok(())
}

fn hook_script(executable: &Path) -> String {
    let executable = shell_quote(&executable.to_string_lossy());
    format!(
        "#!/bin/sh\n\
         {HOOK_MARKER}\n\
         original=\"$(dirname \"$0\")/{BACKUP_NAME}\"\n\
         if [ -x \"$original\" ]; then\n\
           \"$original\" \"$@\" || exit $?\n\
         fi\n\
         {executable} authorship hook \"$1\" >/dev/null 2>&1 || true\n\
         {executable} notes commit-hook 2>/dev/null || true\n\
         {executable} messages notice 2>/dev/null || true\n"
    )
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn set_executable(path: &Path) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|error| format!("inspect commit-msg hook: {error}"))?;
    let mut permissions = metadata.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o111);
    }
    fs::set_permissions(path, permissions).map_err(|error| format!("make commit-msg hook executable: {error}"))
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
    let Some(author) = opencode::active_author(&repo, now_ms()) else {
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
}

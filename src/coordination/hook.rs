use std::{env, fs, io::ErrorKind};

use crate::{git::Repo, git_hooks};

pub(crate) fn install(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    let executable = env::current_exe().map_err(|error| format!("resolve git-flow executable: {error}"))?;
    git_hooks::install_hook(&hooks_dir, &git_hooks::PRE_COMMIT, &executable)
}

pub(crate) fn uninstall(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    let spec = &git_hooks::PRE_COMMIT;
    let hook_path = hooks_dir.join(spec.name);
    let contents = match fs::read_to_string(&hook_path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err("no git-flow pre-commit hook is installed".to_owned());
        }
        Err(error) => return Err(format!("read pre-commit hook: {error}")),
    };
    let legacy = contents.contains(git_hooks::COORDINATION_MARKER);
    if !legacy && !contents.contains(spec.marker) {
        return Err("pre-commit hook is not managed by git-flow".to_owned());
    }
    fs::remove_file(&hook_path).map_err(|error| format!("remove pre-commit hook: {error}"))?;
    let backup_name = if legacy { spec.legacy_backup_name.unwrap_or(spec.backup_name) } else { spec.backup_name };
    let backup = hooks_dir.join(backup_name);
    let mut restored = false;
    if backup.exists() {
        fs::rename(&backup, &hook_path).map_err(|error| format!("restore original pre-commit hook: {error}"))?;
        restored = true;
    }
    if legacy && !restored {
        let canonical = hooks_dir.join(spec.backup_name);
        if canonical.exists() {
            fs::rename(&canonical, &hook_path).map_err(|error| format!("restore original pre-commit hook: {error}"))?;
        }
    }
    git_hooks::remove_executable_record(&hook_path);
    Ok(())
}

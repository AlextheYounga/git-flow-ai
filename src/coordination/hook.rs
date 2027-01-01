use std::{env, fs, io::ErrorKind};

use crate::{git::Repo, git_hooks};

pub(crate) fn install(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    let executable = env::current_exe().map_err(|error| format!("resolve git-flow executable: {error}"))?;
    git_hooks::install_hook(&hooks_dir, &git_hooks::COORDINATION_PRE_COMMIT, &executable)
}

pub(crate) fn uninstall(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    let spec = &git_hooks::COORDINATION_PRE_COMMIT;
    let hook_path = hooks_dir.join(spec.name);
    match fs::read_to_string(&hook_path) {
        Ok(contents) if contents.contains(spec.marker) => {}
        Ok(_) => return Err("pre-commit hook is not managed by git-flow coordination".to_owned()),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err("no coordination pre-commit hook is installed".to_owned());
        }
        Err(error) => return Err(format!("read pre-commit hook: {error}")),
    }
    fs::remove_file(&hook_path).map_err(|error| format!("remove pre-commit hook: {error}"))?;
    let backup = hooks_dir.join(spec.backup_name);
    if backup.exists() {
        fs::rename(&backup, &hook_path).map_err(|error| format!("restore original pre-commit hook: {error}"))?;
    }
    git_hooks::remove_executable_record(&hook_path);
    Ok(())
}

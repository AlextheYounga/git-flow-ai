use std::{env, fs, io::ErrorKind, path::Path};

use crate::git::Repo;

const HOOK_MARKER: &str = "# git-flow coordination hook";
const BACKUP_NAME: &str = "pre-commit.pre-git-flow-coordination";

pub(crate) fn install(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    fs::create_dir_all(&hooks_dir).map_err(|error| format!("create hooks directory: {error}"))?;
    let hook_path = hooks_dir.join("pre-commit");
    if hook_path.exists() {
        let existing = fs::read_to_string(&hook_path).unwrap_or_default();
        if !existing.contains(HOOK_MARKER) {
            let backup = hooks_dir.join(BACKUP_NAME);
            if backup.exists() {
                return Err(format!("cannot preserve existing pre-commit hook: {} already exists", backup.display()));
            }
            fs::rename(&hook_path, &backup).map_err(|error| format!("preserve existing pre-commit hook: {error}"))?;
        }
    }
    let executable = env::current_exe().map_err(|error| format!("resolve git-flow executable: {error}"))?;
    let script = hook_script(&executable);
    fs::write(&hook_path, script).map_err(|error| format!("write pre-commit hook: {error}"))?;
    set_executable(&hook_path)?;
    Ok(())
}

pub(crate) fn uninstall(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    let hook_path = hooks_dir.join("pre-commit");
    match fs::read_to_string(&hook_path) {
        Ok(contents) if contents.contains(HOOK_MARKER) => {}
        Ok(_) => return Err("pre-commit hook is not managed by git-flow coordination".to_owned()),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err("no coordination pre-commit hook is installed".to_owned());
        }
        Err(error) => return Err(format!("read pre-commit hook: {error}")),
    }
    fs::remove_file(&hook_path).map_err(|error| format!("remove pre-commit hook: {error}"))?;
    let backup = hooks_dir.join(BACKUP_NAME);
    if backup.exists() {
        fs::rename(&backup, &hook_path).map_err(|error| format!("restore original pre-commit hook: {error}"))?;
    }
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
         {executable} messages notice 2>/dev/null || true\n"
    )
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn set_executable(path: &Path) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|error| format!("inspect pre-commit hook: {error}"))?;
    let mut permissions = metadata.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(permissions.mode() | 0o111);
    }
    fs::set_permissions(path, permissions).map_err(|error| format!("make pre-commit hook executable: {error}"))
}

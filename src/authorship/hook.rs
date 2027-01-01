use std::env;

use crate::{git::Repo, git_hooks};

pub(crate) fn install(repo: &Repo) -> Result<(), String> {
    let hooks_dir = repo.hooks_dir()?;
    let executable = env::current_exe().map_err(|error| format!("resolve git-flow executable: {error}"))?;
    for spec in &git_hooks::MANAGED_HOOKS {
        git_hooks::install_hook(&hooks_dir, spec, &executable)?;
    }
    Ok(())
}

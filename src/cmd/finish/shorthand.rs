use std::io::{self, Write};

use crate::{config::Config, errors::FlowError, git::Repo};

pub(super) fn detect_current_branch_type(
    repo: &Repo,
    config: &Config,
) -> Result<String, FlowError> {
    let current = repo
        .current_branch()
        .map_err(|error| FlowError::git("get current branch", error))?
        .filter(|branch| !branch.is_empty() && branch != "HEAD")
        .ok_or_else(|| FlowError::InvalidInput("no current branch".to_owned()))?;
    let matches = config
        .branches
        .iter()
        .filter(|(_, branch)| branch.branch_type == "topic" && current.starts_with(&branch.prefix))
        .map(|(branch_type, _)| branch_type.clone())
        .collect::<Vec<_>>();

    match matches.as_slice() {
        [branch_type] => Ok(branch_type.clone()),
        [] => Err(FlowError::InvalidInput(format!(
            "current branch '{current}' is not a valid topic branch (use explicit command, e.g., git flow feature finish)"
        ))),
        _ => {
            println!(
                "Ambiguous branch '{current}' matches multiple types: {}",
                matches.join(", ")
            );
            print!("Use explicit command? [Y/n]: ");
            io::stdout()
                .flush()
                .map_err(|error| FlowError::git("write confirmation prompt", error.to_string()))?;
            let mut response = String::new();
            io::stdin()
                .read_line(&mut response)
                .map_err(|error| FlowError::git("read confirmation", error.to_string()))?;
            if response.trim().eq_ignore_ascii_case("n") {
                Err(FlowError::External("operation cancelled".to_owned()))
            } else {
                Err(FlowError::InvalidInput(
                    "please use explicit command (e.g., git flow feature finish)".to_owned(),
                ))
            }
        }
    }
}

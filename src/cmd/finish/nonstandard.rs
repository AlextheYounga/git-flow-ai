use std::io::{self, Write};

use crate::{config::BranchConfig, errors::FlowError};

use super::options::FinishOptions;

pub(super) fn confirm(
    branch: &str,
    branch_type: &str,
    branch_config: &BranchConfig,
    options: &FinishOptions,
) -> Result<(), FlowError> {
    println!(
        "Warning: Branch '{branch}' is not a standard {branch_type} branch (missing prefix '{}').",
        branch_config.prefix
    );
    println!("Finishing this branch will:");
    println!(
        "1. Merge it into '{}' using the {} strategy",
        branch_config.parent, options.strategy
    );
    let mut step = 2;
    if options.should_tag {
        println!("{step}. Create a tag '{}'", options.tag_name);
        step += 1;
    }
    println!("{step}. Delete the branch after successful merge\n");
    print!("Do you want to continue? [y/N]: ");
    io::stdout()
        .flush()
        .map_err(|error| FlowError::git("write confirmation prompt", error.to_string()))?;
    let mut response = String::new();
    io::stdin()
        .read_line(&mut response)
        .map_err(|error| FlowError::git("read confirmation", error.to_string()))?;
    if response.trim().eq_ignore_ascii_case("y") {
        Ok(())
    } else {
        Err(FlowError::External(
            "operation cancelled by user".to_owned(),
        ))
    }
}

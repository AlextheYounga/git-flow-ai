use std::{ffi::OsString, path::Path, process::ExitCode};

use crate::{errors::FlowError, git_hooks};

pub(in crate::cmd) fn run(arguments: &[OsString]) -> ExitCode {
    let Some(kind) = arguments.first().and_then(|kind| kind.to_str()) else {
        return report(&FlowError::InvalidInput("missing Git hook kind".to_owned()));
    };
    let Some(backup_name) = arguments.get(1).and_then(|name| name.to_str()) else {
        return report(&FlowError::InvalidInput("missing Git hook backup name".to_owned()));
    };
    let Some(hook_path) = arguments.get(2) else {
        return report(&FlowError::InvalidInput("missing Git hook path".to_owned()));
    };
    let hook_arguments = arguments.get(3..).unwrap_or_default();
    match git_hooks::run(kind, backup_name, Path::new(hook_path), hook_arguments) {
        Ok(code) => ExitCode::from(code),
        Err(error) => report(&error),
    }
}

fn report(error: &FlowError) -> ExitCode {
    eprintln!("Error: {error}");
    ExitCode::from(error.exit_code())
}

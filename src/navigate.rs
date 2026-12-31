use std::path::{Path, PathBuf};

const ENVIRONMENT_VARIABLE: &str = "GIT_FLOW_CD_FILE";

pub(crate) fn destination_file() -> Option<PathBuf> {
    let file = std::env::var_os(ENVIRONMENT_VARIABLE)?;
    if file.is_empty() {
        return None;
    }
    let file = PathBuf::from(file);
    Some(if file.is_absolute() {
        file
    } else {
        std::env::current_dir()
            .map(|current| current.join(&file))
            .unwrap_or(file)
    })
}

pub(crate) fn write_destination(path: &Path) -> Result<(), String> {
    let Some(file) = destination_file() else {
        return Ok(());
    };
    write_destination_to(&file, path)
}

pub(crate) fn write_destination_to(file: &Path, path: &Path) -> Result<(), String> {
    let destination = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()
            .map(|current| current.join(path))
            .unwrap_or_else(|_| path.to_owned())
    };
    std::fs::write(file, format!("{}\n", destination.display())).map_err(|error| {
        format!(
            "failed to write navigation destination to {}: {error}",
            file.display()
        )
    })
}

pub(crate) fn shell_init_tip(quiet: bool) {
    if !quiet && destination_file().is_none() {
        println!("Tip: run 'git flow shell-init <shell>' for automatic directory switching");
    }
}

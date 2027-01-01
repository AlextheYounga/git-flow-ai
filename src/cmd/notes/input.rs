use std::io::{self, Read};

use crate::errors::FlowError;

pub(super) fn read_stdin() -> Result<String, FlowError> {
    let mut content = String::new();
    io::stdin()
        .lock()
        .read_to_string(&mut content)
        .map_err(|error| FlowError::git("read note content from stdin", error.to_string()))?;
    Ok(content)
}

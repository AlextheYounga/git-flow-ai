/// Whether a shell command may create a commit. Harness session records use
/// this only to locate candidate operations and prompt-window boundaries; it
/// is never treated as proof of which session made a commit.
pub(crate) fn command_may_create_commit(command: &str) -> bool {
    for segment in command.split([';', '&', '|', '\n']) {
        let tokens: Vec<&str> = segment.split_whitespace().collect();
        let Some(mut index) = tokens.iter().position(|token| *token == "git" || token.ends_with("/git")) else {
            continue;
        };
        index += 1;
        while index < tokens.len() {
            let token = tokens[index];
            if token.starts_with('-') {
                if matches!(token, "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace") {
                    index += 2;
                } else {
                    index += 1;
                }
                continue;
            }
            match token {
                "commit" | "merge" | "cherry-pick" | "rebase" | "revert" => return true,
                "flow" => {
                    return tokens[index + 1..].iter().any(|token| {
                        matches!(*token, "start" | "finish" | "integrate" | "update" | "rebase" | "ship")
                    });
                }
                _ => break,
            }
        }
    }
    false
}

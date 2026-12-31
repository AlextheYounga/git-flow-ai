use std::{
    io::{self, ErrorKind, IsTerminal, Read, Write},
    path::Path,
    process::{Command, Stdio},
};

use crate::harness;

struct ClipboardCommand {
    program: &'static str,
    args: &'static [&'static str],
}

#[cfg(not(windows))]
const CLIPBOARD_COMMANDS: &[ClipboardCommand] = &[
    ClipboardCommand { program: "wl-copy", args: &[] },
    ClipboardCommand { program: "xclip", args: &["-selection", "clipboard"] },
    ClipboardCommand { program: "pbcopy", args: &[] },
];

#[cfg(windows)]
const CLIPBOARD_COMMANDS: &[ClipboardCommand] = &[ClipboardCommand { program: "clip", args: &[] }];

pub(super) fn announce(branch: &str, worktree: Option<&Path>, clipboard: Option<bool>) {
    let prompt = starter_prompt(branch, worktree);
    println!("Starter prompt:");
    println!("{prompt}");
    if !clipboard.unwrap_or_else(human_interactive_terminal) {
        return;
    }
    match copy_to_clipboard(&prompt) {
        Ok(()) => println!("Copied starter prompt to clipboard"),
        Err(error) => eprintln!("Warning: could not copy starter prompt to clipboard: {error}"),
    }
}

fn human_interactive_terminal() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal() && !harness::agent_detected()
}

fn starter_prompt(branch: &str, worktree: Option<&Path>) -> String {
    match worktree {
        Some(path) => format!("Branch: {branch} · Worktree: {}", path.display()),
        None => format!("Branch: {branch}"),
    }
}

fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let mut failures = Vec::new();
    for candidate in CLIPBOARD_COMMANDS {
        let spawned = Command::new(candidate.program)
            .args(candidate.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                failures.push(format!("{}: {error}", candidate.program));
                continue;
            }
        };
        let write_error = child.stdin.take().and_then(|mut stdin| stdin.write_all(text.as_bytes()).err());
        // wl-copy and xclip fork a background selection owner that inherits stderr and
        // outlives the direct child. Wait for the child process only and never drain
        // stderr on success, so we do not block until that background owner exits.
        let status = match child.wait() {
            Ok(status) => status,
            Err(error) => {
                failures.push(format!("{}: {error}", candidate.program));
                continue;
            }
        };
        if write_error.is_none() && status.success() {
            return Ok(());
        }
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        let stderr = stderr.trim();
        let detail = if let Some(error) = write_error {
            format!("failed to send text: {error}")
        } else if stderr.is_empty() {
            status.to_string()
        } else {
            stderr.to_owned()
        };
        failures.push(format!("{}: {detail}", candidate.program));
    }
    if failures.is_empty() {
        let tried = CLIPBOARD_COMMANDS.iter().map(|candidate| candidate.program).collect::<Vec<_>>().join(", ");
        Err(format!("no clipboard tool found (tried {tried})"))
    } else {
        Err(failures.join("; "))
    }
}

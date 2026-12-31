use super::support::git_flow;

fn completion(shell: &str) -> std::process::Output {
    let directory = tempfile::tempdir().expect("create command directory");
    git_flow(directory.path(), &["completion", shell])
}

// Bash output must register the binary itself and provide Git's expected
// `_git_flow` hook, so the same command tree completes both invocation forms.
#[test]
fn generates_bash_completion_and_git_subcommand_bridge() {
    let output = completion("bash");
    assert!(
        output.status.success(),
        "completion failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let script = String::from_utf8_lossy(&output.stdout);
    assert!(script.contains("complete -F _git__flow"));
    assert!(script.contains("_git_flow()"));
    assert!(script.contains("_git__flow git-flow"));
}

// Zsh's Git dispatcher calls `_git-flow` with `flow` as its command name;
// rewriting that word lets the generated completion logic recognize git-flow.
#[test]
fn generates_zsh_completion_and_git_subcommand_bridge() {
    let output = completion("zsh");
    assert!(
        output.status.success(),
        "completion failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let script = String::from_utf8_lossy(&output.stdout);
    assert!(script.contains("_git-flow()"));
    assert!(script.contains("words[1]=git-flow"));
}

// Fish needs registrations for `git flow` as well as `git-flow`; generating
// both command trees keeps nested completions sourced from the real parser.
#[test]
fn generates_fish_completion_for_both_invocation_forms() {
    let output = completion("fish");
    assert!(
        output.status.success(),
        "completion failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let script = String::from_utf8_lossy(&output.stdout);
    assert!(script.contains("complete -c git-flow"));
    assert!(script.contains("complete -c git"));
    assert!(script.contains("__fish_git_flow_subcommand_needs_command"));
    assert!(script.contains("__fish_git_flow_subcommand_using_subcommand flow"));
    assert!(script.contains("-a \"feature\""));
}

// PowerShell completion is intentionally generated only for the executable,
// matching the upstream shell integration surface.
#[test]
fn generates_powershell_completion_for_git_flow() {
    let output = completion("powershell");
    assert!(
        output.status.success(),
        "completion failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("git-flow"));
}

// Limiting shell names to supported generators makes invalid installation
// commands fail immediately instead of producing an incomplete script.
#[test]
fn rejects_an_unsupported_shell() {
    let directory = tempfile::tempdir().expect("create command directory");
    let output = git_flow(directory.path(), &["completion", "invalid"]);
    assert!(!output.status.success());
}

// A shell is required because generating an unspecified completion format
// would leave installation behavior ambiguous.
#[test]
fn requires_a_shell_argument() {
    let directory = tempfile::tempdir().expect("create command directory");
    let output = git_flow(directory.path(), &["completion"]);
    assert!(!output.status.success());
}

use std::fs;
use std::path::Path;
use std::process::Output;

use super::support::{run_git, run_git_flow_with_env};
use crate::skills::support::{
    SKILL_NAMES, bundled, bundled_file, home, read_skill, skill_file, skill_path, write_skill,
};

fn repository() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("create repository directory");
    run_git(directory.path(), &["init", "--initial-branch=main"]);
    run_git(directory.path(), &["config", "user.name", "Test User"]);
    run_git(directory.path(), &["config", "user.email", "test@example.com"]);
    fs::write(directory.path().join("README.md"), "# Test repository").expect("write initial file");
    run_git(directory.path(), &["add", "README.md"]);
    run_git(directory.path(), &["commit", "-m", "Initial commit"]);
    directory
}

fn run_init(directory: &Path, home: &Path, extra: &[&str]) -> Output {
    let mut arguments = vec!["init", "--defaults"];
    arguments.extend_from_slice(extra);
    run_git_flow_with_env(directory, &arguments, &[("HOME", home.to_str().expect("UTF-8 home path"))])
}

// `git flow init` must install the bundled agent skills automatically and
// globally (HOME/.agents/skills) without any extra flag, reporting what it
// installed, while the initialization itself still succeeds.
#[test]
fn init_installs_bundled_skills_globally_by_default() {
    let directory = repository();
    let home = home();

    let output = run_init(directory.path(), home.path(), &[]);
    assert!(output.status.success(), "init failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Git flow has been initialized"), "{stdout}");
    for name in SKILL_NAMES {
        assert!(
            stdout.contains(&format!("installed: {name}")),
            "{stdout}\nSTDERR: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(read_skill(&skill_file(home.path(), name)), bundled(name));
    }
    assert_eq!(
        read_skill(&skill_path(home.path(), "git-flow", "references/planning.md")),
        bundled_file("git-flow", "references/planning.md")
    );
}

// Init must never clobber an existing skill entry — the user may keep
// hand-maintained skills there — so a pre-existing entry is reported as kept
// with its content intact, while the remaining skills are still installed.
#[test]
fn init_leaves_existing_skill_entries_untouched() {
    let directory = repository();
    let home = home();
    write_skill(home.path(), "git-flow", "customized content");

    let output = run_init(directory.path(), home.path(), &[]);
    assert!(output.status.success(), "init failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("kept existing: git-flow (--force to refresh)"), "{stdout}");
    assert!(stdout.contains("installed: contextual-commits"), "{stdout}");
    assert_eq!(read_skill(&skill_file(home.path(), "git-flow")), "customized content");
}

// --no-skills must keep init from touching any skill location, for
// environments where the global agent directory is managed another way.
#[test]
fn no_skills_skips_installation() {
    let directory = repository();
    let home = home();

    let output = run_init(directory.path(), home.path(), &["--no-skills"]);
    assert!(output.status.success(), "init failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Git flow has been initialized"), "{stdout}");
    assert!(!stdout.contains("Skills directory"), "{stdout}");
    assert!(!home.path().join(".agents").exists());
}

// Init's --local selects repository-local storage for configuration and, by
// the same choice, places the agent skills inside the repository so they can
// be committed and shared instead of landing in the home directory.
#[test]
fn init_local_places_skills_in_the_repository() {
    let directory = repository();
    let home = home();

    let output = run_init(directory.path(), home.path(), &["--local"]);
    assert!(output.status.success(), "init failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Skills directory:"), "{stdout}");
    for name in SKILL_NAMES {
        let installed = directory.path().join(".agents").join("skills").join(name).join("SKILL.md");
        assert_eq!(read_skill(&installed), bundled(name));
        assert!(!skill_file(home.path(), name).exists(), "{name} was installed globally anyway");
    }
    assert!(!home.path().join(".agents").exists());
}

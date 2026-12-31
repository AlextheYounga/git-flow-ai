use std::fs;

use super::support::{
    SKILL_NAMES, bundled, bundled_file, home, read_skill, repository, run, skill_file, skills_directory,
};

// --local must install into .agents/skills at the repository (worktree) root
// instead of the home directory, so a repository can commit and share its own
// skill copies, and the global location must stay untouched.
#[test]
fn add_local_installs_into_the_repository_instead_of_the_home() {
    let directory = repository();
    let home = home();

    let output = run(directory.path(), home.path(), &["skills", "add", "--local"]);
    assert!(output.status.success(), "skills add --local failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("Skills directory: {}", skills_directory(directory.path()).display())),
        "{stdout}"
    );
    for name in SKILL_NAMES {
        let installed = directory.path().join(".agents").join("skills").join(name).join("SKILL.md");
        assert_eq!(fs::read_to_string(&installed).expect("read local skill"), bundled(name));
        assert!(!skill_file(home.path(), name).exists(), "{name} was installed globally anyway");
    }
    let recall = directory.path().join(".agents").join("skills").join("git-flow").join("references").join("recall.md");
    assert_eq!(
        fs::read_to_string(&recall).expect("read local reference"),
        bundled_file("git-flow", "references/recall.md")
    );
    assert!(!home.path().join(".agents").exists());
}

// The local target is defined as the repository root, so invoking --local from
// a subdirectory must still place skills at the root rather than relative to
// the caller.
#[test]
fn add_local_resolves_to_the_repository_root_from_a_subdirectory() {
    let directory = repository();
    let home = home();
    let subdirectory = directory.path().join("docs");
    fs::create_dir_all(&subdirectory).expect("create subdirectory");

    let output = run(&subdirectory, home.path(), &["skills", "add", "--local", "git-flow"]);
    assert!(output.status.success(), "skills add --local failed: {}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        read_skill(&directory.path().join(".agents").join("skills").join("git-flow").join("SKILL.md")),
        bundled("git-flow")
    );
}

// A local installation is only meaningful inside a repository; outside one,
// --local must fail instead of guessing a location.
#[test]
fn local_target_requires_a_repository() {
    let outside = tempfile::tempdir().expect("create non-repository directory");
    let home = home();

    let output = run(outside.path(), home.path(), &["skills", "add", "--local"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("not a git repository"));
    assert!(!outside.path().join(".agents").exists());
}

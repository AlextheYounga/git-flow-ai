use super::support::{SKILL_NAMES, bundled, bundled_file, home, read_skill, repository, run, skill_file, skill_path};

// `git flow skills add` must install every bundled skill directory into
// <HOME>/.agents/skills — a location agent harnesses such as OpenCode scan —
// with `SKILL.md` and any supporting reference files matching the bundled
// documents, and a repeat run must find the installed copies identical and
// change nothing (idempotent refresh).
#[test]
fn add_installs_all_bundled_skills_globally_and_is_idempotent() {
    let directory = repository();
    let home = home();

    let first = run(directory.path(), home.path(), &["skills", "add"]);
    assert!(first.status.success(), "skills add failed: {}", String::from_utf8_lossy(&first.stderr));
    let stdout = String::from_utf8_lossy(&first.stdout);
    for name in SKILL_NAMES {
        assert!(stdout.contains(&format!("installed: {name}")), "{stdout}");
        assert_eq!(read_skill(&skill_file(home.path(), name)), bundled(name), "mangled copy of {name}");
    }
    // Supporting files live beside SKILL.md and install with the skill, because
    // the agent reads them on demand through the skill's base directory.
    for relative in ["references/planning.md", "references/recall.md"] {
        assert_eq!(read_skill(&skill_path(home.path(), "git-flow", relative)), bundled_file("git-flow", relative));
    }

    let second = run(directory.path(), home.path(), &["skills", "add"]);
    assert!(second.status.success());
    let stdout = String::from_utf8_lossy(&second.stdout);
    for name in SKILL_NAMES {
        assert!(stdout.contains(&format!("up to date: {name}")), "{stdout}");
        assert!(!stdout.contains(&format!("installed: {name}")), "{stdout}");
    }
}

// Selecting one skill must install only that skill, and an unknown name must
// be refused with the available names so callers can correct themselves.
#[test]
fn add_installs_one_requested_skill_and_rejects_unknown_names() {
    let directory = repository();
    let home = home();

    let output = run(directory.path(), home.path(), &["skills", "add", "contextual-commits"]);
    assert!(output.status.success(), "skills add failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("installed: contextual-commits"), "{stdout}");
    assert_eq!(read_skill(&skill_file(home.path(), "contextual-commits")), bundled("contextual-commits"));
    assert!(!skill_file(home.path(), "git-flow").exists(), "git-flow was installed anyway");

    let unknown = run(directory.path(), home.path(), &["skills", "add", "nosuch"]);
    assert_eq!(unknown.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&unknown.stderr);
    assert!(stderr.contains("unknown skill 'nosuch'; available: contextual-commits, git-flow"), "{stderr}");
}

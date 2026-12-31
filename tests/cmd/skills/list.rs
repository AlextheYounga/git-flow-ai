use std::fs;

use super::support::{SKILL_NAMES, home, repository, run, skill_path, skills_directory, write_skill};

// `skills list` must show the bundled inventory with placement and per-skill
// status — missing, up to date, or differs — so agents can tell what is
// installed and where before writing anything.
#[test]
fn list_reports_bundled_skills_and_install_status() {
    let directory = repository();
    let home = home();

    let output = run(directory.path(), home.path(), &["skills", "list"]);
    assert!(output.status.success(), "skills list failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(&format!("Skills directory: {}", skills_directory(home.path()).display())), "{stdout}");
    for name in SKILL_NAMES {
        assert!(stdout.contains(name), "{stdout}");
    }
    assert_eq!(stdout.matches("missing").count(), SKILL_NAMES.len(), "{stdout}");

    run(directory.path(), home.path(), &["skills", "add", "git-flow"]);
    let after = run(directory.path(), home.path(), &["skills", "list"]);
    let stdout = String::from_utf8_lossy(&after.stdout);
    assert_eq!(stdout.matches("up to date").count(), 1, "{stdout}");
    assert_eq!(stdout.matches("missing").count(), SKILL_NAMES.len() - 1, "{stdout}");
    assert!(stdout.contains("Work with the project's git-flow workflow"), "{stdout}");
}

// An installed skill that no longer matches the bundle must be reported as
// differing rather than silently treated as current, whether the edited file
// is the entry document or a supporting reference, so a stale or hand-edited
// copy is visible.
#[test]
fn list_reports_modified_installations_as_differing() {
    let directory = repository();
    let home = home();

    let installed = run(directory.path(), home.path(), &["skills", "add", "git-flow"]);
    assert!(installed.status.success(), "skills add failed: {}", String::from_utf8_lossy(&installed.stderr));

    write_skill(home.path(), "git-flow", "hand-edited content");
    let output = run(directory.path(), home.path(), &["skills", "list"]);
    assert!(output.status.success(), "skills list failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.matches("differs").count(), 1, "{stdout}");
    assert!(!stdout.contains("up to date"), "{stdout}");

    run(directory.path(), home.path(), &["skills", "add", "git-flow", "--force"]);
    fs::write(skill_path(home.path(), "git-flow", "references/recall.md"), "hand-edited reference")
        .expect("edit installed reference");
    let output = run(directory.path(), home.path(), &["skills", "list"]);
    assert!(output.status.success(), "skills list failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout.matches("differs").count(), 1, "{stdout}");
    assert!(!stdout.contains("up to date"), "{stdout}");
}

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;

use super::support::{
    SKILL_NAMES, bundled, bundled_file, home, read_skill, repository, run, skill_file, skill_path, skills_directory,
    write_skill,
};

// A skill entry the tool did not install — a directory with customized content
// — must survive `skills add` untouched, because the user may keep their own
// skill sources in the target location. Only --force may replace it.
#[test]
fn add_keeps_a_foreign_directory_until_forced() {
    let directory = repository();
    let home = home();

    write_skill(home.path(), "git-flow", "customized content");

    let kept = run(directory.path(), home.path(), &["skills", "add"]);
    assert!(kept.status.success(), "skills add failed: {}", String::from_utf8_lossy(&kept.stderr));
    let stdout = String::from_utf8_lossy(&kept.stdout);
    assert!(stdout.contains("kept existing: git-flow (--force to refresh)"), "{stdout}");
    assert!(stdout.contains("installed: contextual-commits"), "{stdout}");
    assert_eq!(read_skill(&skill_file(home.path(), "git-flow")), "customized content");

    let forced = run(directory.path(), home.path(), &["skills", "add", "--force"]);
    assert!(forced.status.success(), "skills add --force failed: {}", String::from_utf8_lossy(&forced.stderr));
    let stdout = String::from_utf8_lossy(&forced.stdout);
    assert!(stdout.contains("replaced: git-flow"), "{stdout}");
    assert!(stdout.contains("up to date: contextual-commits"), "{stdout}");
    assert_eq!(read_skill(&skill_file(home.path(), "git-flow")), bundled("git-flow"));
    assert_eq!(
        read_skill(&skill_path(home.path(), "git-flow", "references/recall.md")),
        bundled_file("git-flow", "references/recall.md")
    );
}

// A symlinked skill entry — how a hand-maintained skills checkout is usually
// wired in — must be kept by `skills add`, and --force must remove the link
// itself rather than writing through it, leaving the link target's files
// alone.
#[cfg(unix)]
#[test]
fn add_keeps_a_symlinked_entry_until_forced_without_following_it() {
    let directory = repository();
    let home = home();

    let personal = tempfile::tempdir().expect("create personal skills directory");
    fs::write(personal.path().join("SKILL.md"), "personal content").expect("write personal skill");
    fs::create_dir_all(skills_directory(home.path())).expect("create skills directory");
    symlink(personal.path(), skills_directory(home.path()).join("contextual-commits"))
        .expect("create symlinked skill entry");

    let kept = run(directory.path(), home.path(), &["skills", "add"]);
    assert!(kept.status.success(), "skills add failed: {}", String::from_utf8_lossy(&kept.stderr));
    let stdout = String::from_utf8_lossy(&kept.stdout);
    assert!(stdout.contains("kept existing: contextual-commits (--force to refresh)"), "{stdout}");
    assert!(stdout.contains("installed: git-flow"), "{stdout}");
    assert!(skills_directory(home.path()).join("contextual-commits").symlink_metadata().expect("entry").is_symlink());
    assert_eq!(read_skill(&personal.path().join("SKILL.md")), "personal content");

    let forced = run(directory.path(), home.path(), &["skills", "add", "--force"]);
    assert!(forced.status.success(), "skills add --force failed: {}", String::from_utf8_lossy(&forced.stderr));
    let stdout = String::from_utf8_lossy(&forced.stdout);
    assert!(stdout.contains("replaced: contextual-commits"), "{stdout}");
    assert_eq!(read_skill(&skill_file(home.path(), "contextual-commits")), bundled("contextual-commits"));
    assert_eq!(read_skill(&personal.path().join("SKILL.md")), "personal content");
}

// --force only exists to refresh entries that already exist; a fresh install
// must not report replacement, so the report distinguishes installing from
// replacing.
#[test]
fn force_leaves_fresh_installs_marked_as_installed() {
    let directory = repository();
    let home = home();

    let output = run(directory.path(), home.path(), &["skills", "add", "--force"]);
    assert!(output.status.success(), "skills add failed: {}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8_lossy(&output.stdout);
    for name in SKILL_NAMES {
        assert!(stdout.contains(&format!("installed: {name}")), "{stdout}");
        assert!(!stdout.contains(&format!("replaced: {name}")), "{stdout}");
    }
}

use std::{path::Path, process::Command};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use super::{
    integrate_support::{
        assert_success, branch_tip, commit_on, output_text, setup, tag_exists, tag_is_annotated,
        tag_message,
    },
    support::{git, git_flow},
};

// An explicit tag is annotated, points at the integrated parent tip, and is
// created after the source history has landed.
#[test]
fn creates_annotated_tag_on_parent_tip() {
    let directory = setup();
    let source_tip = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );

    let integrated = git_flow(
        directory.path(),
        &["integrate", "develop", "--tag", "v2.0.0"],
    );
    assert_success(&integrated, "tagged integrate");
    assert_eq!(branch_tip(directory.path(), "main"), source_tip);
    assert!(tag_exists(directory.path(), "v2.0.0"));
    assert!(tag_is_annotated(directory.path(), "v2.0.0"));
    assert_eq!(
        branch_tip(directory.path(), "v2.0.0^{commit}"),
        branch_tip(directory.path(), "main")
    );
}

// A signed integration tag must contain a cryptographic signature; an isolated
// temporary keyring keeps the test independent of the developer's GPG setup.
#[test]
fn signs_tag_when_requested() {
    if Command::new("gpg").arg("--version").output().is_err() {
        eprintln!("skipping signed-tag scenario because GPG is unavailable");
        return;
    }
    let directory = setup();
    let home = tempfile::tempdir().expect("create ephemeral GPG home");
    secure_gpg_home(home.path()).expect("secure GPG home");
    let generated = Command::new("gpg")
        .args([
            "--batch",
            "--pinentry-mode",
            "loopback",
            "--passphrase",
            "",
            "--quick-generate-key",
            "Test Signer <test@example.com>",
            "default",
            "default",
            "0",
        ])
        .env("GNUPGHOME", home.path())
        .output()
        .expect("run GPG key generation");
    if !generated.status.success() {
        eprintln!(
            "skipping signed-tag scenario because temporary key generation failed: {}",
            String::from_utf8_lossy(&generated.stderr)
        );
        return;
    }
    git(
        directory.path(),
        &["config", "user.signingkey", "test@example.com"],
    );
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );

    let integrated = Command::new(env!("CARGO_BIN_EXE_git-flow"))
        .args(["integrate", "develop", "--tag", "v2.0.0", "--sign"])
        .current_dir(directory.path())
        .env("GNUPGHOME", home.path())
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env(
            "GIT_CONFIG_SYSTEM",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .output()
        .expect("run git-flow with isolated keyring");
    assert_success(&integrated, "signed integrate");
    let tag_object =
        String::from_utf8_lossy(&git(directory.path(), &["cat-file", "-p", "v2.0.0"]).stdout)
            .into_owned();
    assert!(tag_object.contains("-----BEGIN PGP SIGNATURE-----"));
}

fn secure_gpg_home(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

// `--notag` overrides both tag-enable and tag-name config, leaving a clean
// history without a tag while still integrating the source commit.
#[test]
fn notag_overrides_configured_tag() {
    let directory = setup();
    let source_tip = commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tag", "true"],
    );
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tagname", "v9"],
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop", "--notag"]);
    assert_success(&integrated, "notag integrate");
    assert_eq!(branch_tip(directory.path(), "main"), source_tip);
    assert!(!tag_exists(directory.path(), "v9"));
}

// If config enables tagging without supplying a name, validation fails before
// moving the parent so the user can correct config without undoing a merge.
#[test]
fn rejects_tagging_enabled_without_name_before_merge() {
    let directory = setup();
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    let parent_before = branch_tip(directory.path(), "main");
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tag", "true"],
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert!(!integrated.status.success());
    assert!(output_text(&integrated).contains("tag name"));
    assert_eq!(branch_tip(directory.path(), "main"), parent_before);
    assert!(!tag_exists(directory.path(), "v2.0.0"));
}

// The message-file option takes precedence over the inline tag message, and its
// contents become the annotated tag's message body.
#[test]
fn message_file_overrides_inline_tag_message() {
    let directory = setup();
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    let message_file = directory.path().join("tag-message.txt");
    std::fs::write(&message_file, "message from file\n").expect("write tag message");
    let message_file = message_file.to_str().expect("UTF-8 message path");

    let integrated = git_flow(
        directory.path(),
        &[
            "integrate",
            "develop",
            "--tag",
            "v2",
            "--message",
            "inline message",
            "--messagefile",
            message_file,
        ],
    );
    assert_success(&integrated, "integrate with tag message file");
    let message = tag_message(directory.path(), "v2");
    assert!(message.contains("message from file"));
    assert!(!message.contains("inline message"));
}

// Tag config provides both the enablement and tag name when no tag flags are
// present, while retaining the annotated-tag guarantee.
#[test]
fn creates_configured_tag() {
    let directory = setup();
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tag", "true"],
    );
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tagname", "v3.0.0"],
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "configured tag integrate");
    assert!(tag_exists(directory.path(), "v3.0.0"));
    assert!(tag_is_annotated(directory.path(), "v3.0.0"));
    assert_eq!(
        branch_tip(directory.path(), "v3.0.0^{commit}"),
        branch_tip(directory.path(), "main")
    );
}

// The explicit name wins over configured tagname; the old configured name is
// not created as an accidental second release marker.
#[test]
fn command_line_tag_name_overrides_config() {
    let directory = setup();
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tag", "true"],
    );
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tagname", "v3.0.0"],
    );

    let integrated = git_flow(
        directory.path(),
        &["integrate", "develop", "--tag", "v4.0.0"],
    );
    assert_success(&integrated, "integrate with explicit tag name");
    assert!(tag_exists(directory.path(), "v4.0.0"));
    assert!(!tag_exists(directory.path(), "v3.0.0"));
}

// Inline --message reaches the annotated tag so release notes do not silently
// fall back to the generated default message.
#[test]
fn uses_inline_tag_message() {
    let directory = setup();
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );

    let integrated = git_flow(
        directory.path(),
        &[
            "integrate",
            "develop",
            "--tag",
            "v2",
            "--message",
            "integrated release",
        ],
    );
    assert_success(&integrated, "integrate with tag message");
    assert!(tag_message(directory.path(), "v2").contains("integrated release"));
}

// Git's truthy `on` config spelling enables tag creation, matching the parser's
// documented compatibility with common git-config boolean values.
#[test]
fn accepts_truthy_on_tag_config() {
    let directory = setup();
    commit_on(
        directory.path(),
        "develop",
        "source.txt",
        "source\n",
        "source change",
    );
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tag", "on"],
    );
    git(
        directory.path(),
        &["config", "gitflow.develop.integrate.tagname", "v3.0.0"],
    );

    let integrated = git_flow(directory.path(), &["integrate", "develop"]);
    assert_success(&integrated, "integrate with on tag config");
    assert!(tag_exists(directory.path(), "v3.0.0"));
    assert!(tag_is_annotated(directory.path(), "v3.0.0"));
}

use super::{
    notes_support::{
        combined, git_flow, git_flow_in_pty, revision, script_available, set_note_content,
    },
    support::{git, repository},
};

fn refs_notes(directory: &std::path::Path) -> String {
    String::from_utf8(git(directory, &["for-each-ref", "refs/notes"]).stdout)
        .expect("for-each-ref output is UTF-8")
}

fn repository_state(directory: &std::path::Path) -> String {
    format!(
        "HEAD={}\nREFS={}\nSTATUS={}\n",
        revision(directory, "HEAD"),
        refs_notes(directory),
        String::from_utf8(git(directory, &["status", "--porcelain"]).stdout)
            .expect("status output is UTF-8")
    )
}

// `view` is consumed both by people in a terminal and by agents parsing
// output. Piped output must preserve the note byte-for-byte (including long
// lines and a missing trailing newline) so Markdown or JSONL consumers do not
// lose structure, while a real terminal should render Markdown instead of
// showing raw markup.
#[test]
fn view_prints_exact_note_text_when_piped_and_renders_markdown_in_terminal() {
    let directory = repository();
    let note = "# Planning note\n\nSome **bold** and `inline code`.\n\nThis intent line is deliberately longer than fifty characters so wrapping would show.\nNo trailing newline";
    set_note_content(directory.path(), None, "HEAD", note);

    let piped = git_flow(directory.path(), &["notes", "view"]);
    assert!(
        piped.status.success(),
        "notes view failed: {}",
        combined(&piped)
    );
    assert_eq!(
        String::from_utf8(piped.stdout).expect("note output is UTF-8"),
        note
    );

    let raw = git_flow(directory.path(), &["notes", "view", "HEAD", "--raw"]);
    assert!(
        raw.status.success(),
        "notes view --raw failed: {}",
        combined(&raw)
    );
    assert_eq!(
        String::from_utf8(raw.stdout).expect("note output is UTF-8"),
        note
    );

    if !script_available() {
        eprintln!("skipping terminal rendering check: util-linux script is not available");
        return;
    }
    let rendered = git_flow_in_pty(directory.path(), &["notes", "view", "HEAD"], &[], b"");
    assert!(
        rendered.status.success(),
        "terminal notes view failed: {}",
        combined(&rendered)
    );
    let text = String::from_utf8_lossy(&rendered.stdout);
    assert!(text.contains("Planning note"), "{text}");
    assert!(text.contains("bold"), "{text}");
    assert!(text.contains("inline code"), "{text}");
    assert!(!text.contains("# Planning note"), "{text}");
    assert!(!text.contains("**bold**"), "{text}");
    assert!(!text.contains("`inline code`"), "{text}");

    let agent_terminal = git_flow_in_pty(
        directory.path(),
        &["notes", "view", "HEAD"],
        &[("OPENCODE", "1")],
        b"",
    );
    assert!(
        agent_terminal.status.success(),
        "agent terminal view failed: {}",
        combined(&agent_terminal)
    );
    let agent_text = String::from_utf8_lossy(&agent_terminal.stdout);
    assert!(agent_text.contains("# Planning note"), "{agent_text}");
    assert!(agent_text.contains("**bold**"), "{agent_text}");
}

// Reading a note must never mutate repository state, and a missing note or
// unknown object must fail loudly instead of printing an empty document that
// could be mistaken for a valid empty note.
#[test]
fn view_reports_missing_notes_and_unknown_objects_without_changing_state() {
    let directory = repository();
    git(
        directory.path(),
        &["commit", "--allow-empty", "-m", "second"],
    );
    set_note_content(directory.path(), None, "HEAD", "note on head");
    let before = repository_state(directory.path());

    let missing = git_flow(directory.path(), &["notes", "view", "HEAD~1"]);
    assert!(!missing.status.success());
    assert!(missing.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&missing.stderr).contains("no note found"),
        "{}",
        combined(&missing)
    );

    let unknown = git_flow(directory.path(), &["notes", "view", "does-not-exist"]);
    assert!(!unknown.status.success());
    assert!(unknown.stdout.is_empty());
    assert!(
        !String::from_utf8_lossy(&unknown.stderr).is_empty(),
        "unknown revision must report an error"
    );

    assert_eq!(repository_state(directory.path()), before);
}

// Notes live under arbitrary refs/notes names. `--ref` must scope `list` and
// `view` to the chosen ref (accepting short and full forms) and reject invalid
// refs before creating or modifying anything.
#[test]
fn notes_commands_scope_to_the_selected_ref_and_reject_invalid_refs() {
    let directory = repository();
    set_note_content(directory.path(), None, "HEAD", "commits note\n");
    set_note_content(directory.path(), Some("review"), "HEAD", "review note\n");

    let default_view = git_flow(directory.path(), &["notes", "view"]);
    assert!(default_view.status.success(), "{}", combined(&default_view));
    assert_eq!(
        String::from_utf8_lossy(&default_view.stdout),
        "commits note\n"
    );

    let short_ref = git_flow(directory.path(), &["notes", "view", "--ref", "review"]);
    assert!(short_ref.status.success(), "{}", combined(&short_ref));
    assert_eq!(String::from_utf8_lossy(&short_ref.stdout), "review note\n");

    let full_ref = git_flow(
        directory.path(),
        &["notes", "view", "HEAD", "--ref", "refs/notes/review"],
    );
    assert!(full_ref.status.success(), "{}", combined(&full_ref));
    assert_eq!(String::from_utf8_lossy(&full_ref.stdout), "review note\n");

    let default_list = git_flow(directory.path(), &["notes", "list"]);
    assert!(default_list.status.success(), "{}", combined(&default_list));
    let default_text = String::from_utf8_lossy(&default_list.stdout);
    assert!(default_text.contains("commits note"), "{default_text}");
    assert!(!default_text.contains("review note"), "{default_text}");

    let review_list = git_flow(
        directory.path(),
        &["notes", "list", "--ref", "refs/notes/review"],
    );
    assert!(review_list.status.success(), "{}", combined(&review_list));
    assert!(String::from_utf8_lossy(&review_list.stdout).contains("review note"));

    let before = refs_notes(directory.path());
    for invalid in ["", "foo..bar", "refs/notes/"] {
        for args in [
            vec!["notes", "list", "--ref", invalid],
            vec!["notes", "view", "--ref", invalid],
        ] {
            let output = git_flow(directory.path(), &args);
            assert_eq!(
                output.status.code(),
                Some(2),
                "ref {invalid:?}: {}",
                combined(&output)
            );
            assert!(
                combined(&output).contains("invalid notes ref"),
                "ref {invalid:?}: {}",
                combined(&output)
            );
        }
    }
    assert_eq!(refs_notes(directory.path()), before);
}

// git-flow's notes surface must work in any Git repository, not only ones
// that ran `git flow init`, and inside linked worktrees whose Git directories
// differ from the main repository, while remaining strictly read-only.
#[test]
fn notes_commands_work_without_git_flow_init_and_in_linked_worktrees() {
    let directory = repository();
    set_note_content(
        directory.path(),
        None,
        "HEAD",
        "# Shared note\n\nshared body\n",
    );

    let parent = tempfile::tempdir().expect("create worktree parent");
    let linked = parent.path().join("linked");
    git(
        directory.path(),
        &[
            "worktree",
            "add",
            "-b",
            "linked",
            linked.to_str().expect("UTF-8 worktree path"),
            "HEAD",
        ],
    );
    let before = repository_state(directory.path());

    let listing = git_flow(&linked, &["notes", "list"]);
    assert!(listing.status.success(), "{}", combined(&listing));
    assert!(
        String::from_utf8_lossy(&listing.stdout).contains("Shared note"),
        "{}",
        String::from_utf8_lossy(&listing.stdout)
    );

    let viewed = git_flow(&linked, &["notes", "view"]);
    assert!(viewed.status.success(), "{}", combined(&viewed));
    assert_eq!(
        String::from_utf8_lossy(&viewed.stdout),
        "# Shared note\n\nshared body\n"
    );
    assert_eq!(repository_state(directory.path()), before);
}

// The notes command must be discoverable through the existing help and
// completion surfaces, and must steer agents toward recall before list.
#[test]
fn help_and_completion_expose_notes_commands_and_recall_guidance() {
    let directory = repository();
    let bare = git_flow(directory.path(), &["notes"]);
    assert!(bare.status.success(), "{}", combined(&bare));
    let bare_text = String::from_utf8_lossy(&bare.stdout);
    assert!(bare_text.contains("Usage: notes"), "{bare_text}");
    assert!(bare_text.contains("list"), "{bare_text}");

    let help = git_flow(directory.path(), &["notes", "--help"]);
    assert!(help.status.success(), "{}", combined(&help));
    let help_text = String::from_utf8_lossy(&help.stdout);
    for command in ["list", "view", "push", "pull", "sync"] {
        assert!(help_text.contains(command), "{help_text}");
    }
    assert!(help_text.contains("git flow recall"), "{help_text}");

    let list_help = git_flow(directory.path(), &["notes", "list", "--help"]);
    assert!(list_help.status.success(), "{}", combined(&list_help));
    let list_help_text = String::from_utf8_lossy(&list_help.stdout);
    assert!(
        list_help_text.contains("git flow recall"),
        "{list_help_text}"
    );
    assert!(list_help_text.contains("--plain"), "{list_help_text}");

    let completion = git_flow(directory.path(), &["completion", "bash"]);
    assert!(completion.status.success(), "{}", combined(&completion));
    let script = String::from_utf8_lossy(&completion.stdout);
    assert!(script.contains("git__flow,notes)"), "{script}");
    assert!(
        script.contains("git__flow__subcmd__notes,list)"),
        "notes list completion should be registered"
    );
    assert!(
        script.contains("git__flow__subcmd__notes,sync)"),
        "notes sync completion should be registered"
    );
}

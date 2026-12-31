use super::{
    notes_support::{
        HARNESS_MARKERS, combined, git_flow, git_flow_in_pty, git_flow_with_env, revision,
        script_available, set_note_content,
    },
    support::{git, repository},
};

// An empty or absent notes ref must finish cleanly without requiring a
// terminal, both in plain pipes and in an interactive terminal, instead of
// dead-ending or opening an empty picker.
#[test]
fn list_reports_empty_notes_without_a_terminal() {
    let directory = repository();
    let piped = git_flow(directory.path(), &["notes", "list"]);
    assert!(
        piped.status.success(),
        "notes list failed: {}",
        combined(&piped)
    );
    assert_eq!(String::from_utf8_lossy(&piped.stdout), "No notes found.\n");

    let plain = git_flow(directory.path(), &["notes", "list", "--plain"]);
    assert!(
        plain.status.success(),
        "notes list --plain failed: {}",
        combined(&plain)
    );
    assert_eq!(String::from_utf8_lossy(&plain.stdout), "No notes found.\n");

    if script_available() {
        for env in [&[][..], &[("OPENCODE", "1")][..]] {
            let terminal = git_flow_in_pty(directory.path(), &["notes", "list"], env, b"");
            assert!(
                terminal.status.success(),
                "terminal notes list failed: {}",
                combined(&terminal)
            );
            let text = String::from_utf8_lossy(&terminal.stdout);
            assert!(text.contains("No notes found."), "{text}");
            assert!(!text.contains("Select note:"), "{text}");
        }
    }

    set_note_content(directory.path(), Some("review"), "HEAD", "# Review note");
    let default_ref = git_flow(directory.path(), &["notes", "list"]);
    assert!(default_ref.status.success());
    assert_eq!(
        String::from_utf8_lossy(&default_ref.stdout),
        "No notes found.\n"
    );
    let review = git_flow(directory.path(), &["notes", "list", "--ref", "review"]);
    assert!(review.status.success(), "{}", combined(&review));
    assert!(String::from_utf8_lossy(&review.stdout).contains("Review note"));
}

// Piped `list` and `--plain` must give agents and scripts a stable, compact
// inventory of notes: one "<short-hash>  <title>" line per note, titles derived
// from the first non-empty heading line or "(empty note)", long Unicode titles
// truncated at 72 characters with an ellipsis, and each entry usable as input
// to `view`. The same plain output must not open a selector under `--plain`.
#[test]
fn list_prints_plain_entries_when_piped_or_requested() {
    let directory = repository();
    let first = revision(directory.path(), "HEAD");
    set_note_content(
        directory.path(),
        None,
        "HEAD",
        "\n\n# Leading heading\n\nbody for the first note\n",
    );

    git(
        directory.path(),
        &["commit", "--allow-empty", "-m", "second"],
    );
    let second = revision(directory.path(), "HEAD");
    let long_title = format!("# {}", "é".repeat(80));
    set_note_content(
        directory.path(),
        None,
        "HEAD",
        &format!("{long_title}\nsecond body\n"),
    );

    git(
        directory.path(),
        &["commit", "--allow-empty", "-m", "third"],
    );
    let third = revision(directory.path(), "HEAD");
    set_note_content(directory.path(), None, "HEAD", "   \n\n");

    let plain = git_flow(directory.path(), &["notes", "list"]);
    assert!(
        plain.status.success(),
        "notes list failed: {}",
        combined(&plain)
    );
    let stdout = String::from_utf8(plain.stdout.clone()).expect("list output is UTF-8");
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{stdout}");

    let first_short = &first[..7];
    let second_short = &second[..7];
    let third_short = &third[..7];
    let expected_long_title = format!("{}…", "é".repeat(72));
    assert!(
        lines.contains(&format!("{first_short}  Leading heading").as_str()),
        "{stdout}"
    );
    assert!(
        lines.contains(&format!("{second_short}  {expected_long_title}").as_str()),
        "{stdout}"
    );
    assert!(
        lines.contains(&format!("{third_short}  (empty note)").as_str()),
        "{stdout}"
    );

    let viewed = git_flow(directory.path(), &["notes", "view", first_short]);
    assert!(
        viewed.status.success(),
        "view by short hash: {}",
        combined(&viewed)
    );
    let viewed_text = String::from_utf8(viewed.stdout).expect("note output is UTF-8");
    assert!(viewed_text.contains("Leading heading"), "{viewed_text}");
    assert!(
        viewed_text.contains("body for the first note"),
        "{viewed_text}"
    );

    let explicit = git_flow(directory.path(), &["notes", "list", "--plain"]);
    assert!(explicit.status.success(), "{}", combined(&explicit));
    assert_eq!(explicit.stdout, plain.stdout);

    if script_available() {
        let terminal = git_flow_in_pty(directory.path(), &["notes", "list", "--plain"], &[], b"");
        assert!(
            terminal.status.success(),
            "terminal --plain failed: {}",
            combined(&terminal)
        );
        let text = String::from_utf8_lossy(&terminal.stdout);
        assert!(text.contains("Leading heading"), "{text}");
        assert!(text.contains("(empty note)"), "{text}");
        assert!(!text.contains("Select note:"), "{text}");
    }
}

// The interactive picker is the human-first list surface: it must show the
// selector and render the chosen note, selecting whichever entry was chosen
// rather than always the first. Body-only markers distinguish the selected
// note from titles that the selector itself displays.
#[test]
fn list_selects_a_note_interactively_in_a_terminal() {
    if !script_available() {
        eprintln!("skipping interactive selection: util-linux script is not available");
        return;
    }
    let directory = repository();
    set_note_content(
        directory.path(),
        None,
        "HEAD",
        "# Alpha note\n\nALPHA-BODY-MARKER **alpha**\n",
    );
    git(
        directory.path(),
        &["commit", "--allow-empty", "-m", "second"],
    );
    set_note_content(
        directory.path(),
        None,
        "HEAD",
        "# Beta note\n\nBETA-BODY-MARKER **beta**\n",
    );

    let plain = git_flow(directory.path(), &["notes", "list"]);
    assert!(plain.status.success(), "{}", combined(&plain));
    let listing = String::from_utf8_lossy(&plain.stdout).into_owned();
    let lines: Vec<String> = listing.lines().map(str::to_owned).collect();
    assert_eq!(lines.len(), 2, "{listing}");
    let beta_index = lines
        .iter()
        .position(|line| line.contains("Beta note"))
        .expect("beta note is listed");
    let input: &[u8] = if beta_index == 0 { b"\r" } else { b"\x1b[B\r" };

    let rendered = git_flow_in_pty(directory.path(), &["notes", "list"], &[], input);
    assert!(
        rendered.status.success(),
        "interactive notes list failed: {}",
        combined(&rendered)
    );
    let text = String::from_utf8_lossy(&rendered.stdout);
    assert!(text.contains("Select note:"), "{text}");
    assert!(text.contains("BETA-BODY-MARKER"), "{text}");
    assert!(text.contains("beta"), "{text}");
    assert!(!text.contains("**beta**"), "{text}");
    assert!(!text.contains("ALPHA-BODY-MARKER"), "{text}");
}

// Agents running shell commands through pipes must get the plain inventory
// automatically, while an agent pseudo-terminal (detected by harness markers)
// must not hang waiting for a menu keypress: it should fail fast with short
// guidance to use recall or --plain. Empty marker values are ignored so a
// human terminal is not misclassified.
#[test]
fn list_hands_non_interactive_agents_a_plain_list_and_warns_on_agent_terminals() {
    let directory = repository();
    set_note_content(directory.path(), None, "HEAD", "# Agent note\n\nAGENT-BODY");

    let piped = git_flow_with_env(
        directory.path(),
        &["notes", "list"],
        &[("OPENCODE_SESSION_ID", "session")],
    );
    assert!(
        piped.status.success(),
        "piped agent list failed: {}",
        combined(&piped)
    );
    let stdout = String::from_utf8_lossy(&piped.stdout);
    assert!(stdout.contains("Agent note"), "{stdout}");
    assert!(!stdout.contains("Select note:"), "{stdout}");

    if !script_available() {
        eprintln!("skipping agent terminal check: util-linux script is not available");
        return;
    }
    for marker in HARNESS_MARKERS {
        let output = git_flow_in_pty(
            directory.path(),
            &["notes", "list"],
            &[(marker, "1")],
            b"\n",
        );
        assert_eq!(
            output.status.code(),
            Some(2),
            "{marker}: expected exit 2, got {}",
            combined(&output)
        );
        let text = combined(&output);
        assert!(text.contains("git flow recall"), "{marker}: {text}");
        assert!(text.contains("--plain"), "{marker}: {text}");
        assert!(!text.contains("Select note:"), "{marker}: {text}");
        assert!(!text.contains("Agent note"), "{marker}: {text}");
        assert!(!text.contains("AGENT-BODY"), "{marker}: {text}");

        let escape_hatch = git_flow_in_pty(
            directory.path(),
            &["notes", "list", "--plain"],
            &[(marker, "1")],
            b"",
        );
        assert!(
            escape_hatch.status.success(),
            "{marker}: --plain should bypass the agent guard: {}",
            combined(&escape_hatch)
        );
        assert!(
            String::from_utf8_lossy(&escape_hatch.stdout).contains("Agent note"),
            "{marker}: {}",
            String::from_utf8_lossy(&escape_hatch.stdout)
        );
    }

    let empty_marker = git_flow_in_pty(
        directory.path(),
        &["notes", "list"],
        &[("OPENCODE", "")],
        b"\r",
    );
    assert!(
        empty_marker.status.success(),
        "empty marker should keep the human picker: {}",
        combined(&empty_marker)
    );
    let text = String::from_utf8_lossy(&empty_marker.stdout);
    assert!(text.contains("Select note:"), "{text}");
    assert!(text.contains("AGENT-BODY"), "{text}");
}

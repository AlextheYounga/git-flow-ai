use std::{env, fs, process::Command};

use super::{
    hooks_support::{git_attempt, head, install_existing_hook, make_executable, ok, run_program, text},
    support::{git, git_flow, git_with_env, repository},
};

// Git-flow's commit-msg wrapper must preserve and run an existing user hook with
// its arguments, stdout/stderr, and exit ordering before its own fail-open
// authorship and coordination work. This protects repository hook policy from
// being replaced or reordered by init.
#[test]
fn commit_msg_hook_chains_existing_hook_with_arguments_output_and_ordering() {
    let directory = repository();
    let repo = directory.path();
    install_existing_hook(
        repo,
        "commit-msg",
        "#!/bin/sh\n\
         printf 'existing-commit-msg-out\\n'\n\
         printf 'existing-commit-msg-err\\n' >&2\n\
         printf '%s\\n' \"$1\" > \"$(git rev-parse --show-toplevel)/existing-commit-msg-arg\"\n\
         printf '\\nExisting-Hook: ran\\n' >> \"$1\"\n",
    );
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    ok(&git_flow(repo, &["feature", "start", "chained", "--no-fetch", "--no-note"]));
    ok(&git_flow(repo, &["messages", "send", "--branch", "feature/chained", "Pending chain notice"]));
    let data_home = tempfile::tempdir().expect("create data home");
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
    fs::write(repo.join("change.txt"), "change\n").expect("write commit change");
    ok(&git(repo, &["add", "change.txt"]));
    let committed = git_with_env(repo, &["commit", "-m", "feat: chained hook"], &[("XDG_DATA_HOME", data_home_path)]);
    let output = text(&committed);
    assert!(committed.status.success(), "commit failed: {output}");
    assert!(output.contains("existing-commit-msg-out"), "existing hook stdout missing: {output}");
    assert!(output.contains("existing-commit-msg-err"), "existing hook stderr missing: {output}");
    let recorded_arg = fs::read_to_string(repo.join("existing-commit-msg-arg")).expect("read existing hook argument");
    assert!(
        recorded_arg.trim().ends_with("COMMIT_EDITMSG"),
        "existing hook did not receive the commit message path: {recorded_arg}"
    );
    let message = String::from_utf8_lossy(&git(repo, &["log", "-1", "--format=%B"]).stdout).into_owned();
    assert!(message.contains("Existing-Hook: ran"), "existing hook message edit lost: {message}");
    let existing_at = output.find("existing-commit-msg-out").expect("existing hook output");
    let notice_at = output.find("Coordination: 1 pending message for branch 'feature/chained'").expect("notice output");
    assert!(existing_at < notice_at, "existing hook must run before git-flow notices: {output}");
    assert!(output.contains("Pending chain notice"), "pending message body missing: {output}");
}

// A failing existing commit-msg hook must stop the commit, keep its output and
// exact exit status, and prevent git-flow's fail-open notice work from running.
// This keeps a repository's own hook policy authoritative.
#[test]
fn commit_msg_original_failure_blocks_commit_and_preserves_status() {
    let directory = repository();
    let repo = directory.path();
    let existing = install_existing_hook(
        repo,
        "commit-msg",
        "#!/bin/sh\nprintf 'blocked-commit-msg-out\\n'\nprintf 'blocked-commit-msg-err\\n' >&2\nexit 7\n",
    );
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    ok(&git_flow(repo, &["feature", "start", "blocked", "--no-fetch", "--no-note"]));
    ok(&git_flow(repo, &["messages", "send", "--branch", "feature/blocked", "Should not be shown"]));
    let data_home = tempfile::tempdir().expect("create data home");
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
    let before = head(repo);
    fs::write(repo.join("change.txt"), "change\n").expect("write commit change");
    ok(&git(repo, &["add", "change.txt"]));
    let committed =
        git_attempt(repo, &["commit", "-m", "feat: blocked by existing hook"], &[("XDG_DATA_HOME", data_home_path)]);
    let output = text(&committed);
    assert!(!committed.status.success(), "existing hook failure must block the commit: {output}");
    assert!(output.contains("blocked-commit-msg-out"), "existing hook stdout missing: {output}");
    assert!(output.contains("blocked-commit-msg-err"), "existing hook stderr missing: {output}");
    assert!(!output.contains("Should not be shown"), "git-flow behavior ran after hook failure: {output}");
    assert_eq!(head(repo), before, "a blocked commit must not move HEAD");

    let direct = run_program(&existing, repo, &["ignored-message-file"], &[]);
    assert_eq!(
        direct.status.code(),
        Some(7),
        "installed hook must preserve the original exit status: {}",
        text(&direct)
    );
    assert!(text(&direct).contains("blocked-commit-msg-out"));
    assert!(text(&direct).contains("blocked-commit-msg-err"));
}

// The installed hook must run the absolute git-flow executable recorded at
// install time, even when that executable's path has spaces and quotes and
// another git-flow is first on PATH. This prevents hooks from silently invoking
// a different binary than the one that initialized the repository.
#[cfg(unix)]
#[test]
fn hooks_use_recorded_absolute_executable_with_spaces_and_quotes_without_path_fallback() {
    let directory = repository();
    let repo = directory.path();
    let install_parent = tempfile::tempdir().expect("create install parent");
    let executable_directory = install_parent.path().join("git flow 'quoted'");
    fs::create_dir_all(&executable_directory).expect("create executable directory");
    let executable = executable_directory.join("git-flow");
    fs::copy(env!("CARGO_BIN_EXE_git-flow"), &executable).expect("copy git-flow executable");
    make_executable(&executable);
    let data_home = tempfile::tempdir().expect("create data home");
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
    let initialized =
        run_program(&executable, repo, &["init", "--defaults", "--no-skills"], &[("XDG_DATA_HOME", data_home_path)]);
    assert!(initialized.status.success(), "init from quoted path failed: {}", text(&initialized));
    let record = fs::read_to_string(repo.join(".git/hooks/commit-msg.git-flow-executable"))
        .expect("read recorded executable path");
    assert_eq!(
        record.trim_end(),
        executable.to_str().expect("UTF-8 executable path"),
        "hook must record the absolute executable path"
    );

    ok(&git_flow(repo, &["feature", "start", "space", "--no-fetch", "--no-note"]));
    ok(&git_flow(repo, &["messages", "send", "--branch", "feature/space", "Use recorded binary"]));
    let decoy_directory = tempfile::tempdir().expect("create decoy directory");
    let decoy = decoy_directory.path().join("git-flow");
    fs::write(&decoy, "#!/bin/sh\nprintf 'decoy-ran\\n' > \"$DECOY_MARKER\"\nexit 99\n").expect("write decoy git-flow");
    make_executable(&decoy);
    let decoy_marker = decoy_directory.path().join("decoy-ran");
    let path = format!(
        "{}:{}",
        decoy_directory.path().to_str().expect("UTF-8 decoy directory"),
        env::var("PATH").unwrap_or_default()
    );
    fs::write(repo.join("change.txt"), "change\n").expect("write commit change");
    ok(&git(repo, &["add", "change.txt"]));
    let committed = git_with_env(
        repo,
        &["commit", "-m", "feat: recorded executable"],
        &[
            ("PATH", path.as_str()),
            ("DECOY_MARKER", decoy_marker.to_str().expect("UTF-8 decoy marker")),
            ("XDG_DATA_HOME", data_home_path),
        ],
    );
    let output = text(&committed);
    assert!(committed.status.success(), "commit with quoted executable path failed: {output}");
    assert!(
        output.contains("1 pending message for branch 'feature/space'"),
        "hook did not use recorded binary: {output}"
    );
    assert!(!decoy_marker.exists(), "hook silently fell back to git-flow from PATH");
}

// A preserved post-commit hook must run before git-flow records authorship,
// keep its output, and still let the already-created commit succeed while the
// post-commit authorship record is written afterward.
#[test]
fn post_commit_hook_chains_existing_hook_before_authorship_record() {
    let directory = repository();
    let repo = directory.path();
    install_existing_hook(
        repo,
        "post-commit",
        "#!/bin/sh\n\
         printf 'existing-post-commit-out\\n'\n\
         printf 'existing-post-commit-err\\n' >&2\n\
         if git notes --ref=refs/notes/authorship show HEAD >/dev/null 2>&1; then\n\
           printf 'present\\n' > \"$(git rev-parse --show-toplevel)/authorship-at-original\"\n\
         else\n\
           printf 'absent\\n' > \"$(git rev-parse --show-toplevel)/authorship-at-original\"\n\
         fi\n",
    );
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    git(repo, &["config", "gitflow.authorship.model", "test/model"]);
    let data_home = tempfile::tempdir().expect("create data home");
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
    fs::write(repo.join("change.txt"), "change\n").expect("write commit change");
    ok(&git(repo, &["add", "change.txt"]));
    let committed =
        git_with_env(repo, &["commit", "-m", "feat: post-commit chain"], &[("XDG_DATA_HOME", data_home_path)]);
    let output = text(&committed);
    assert!(committed.status.success(), "commit failed: {output}");
    assert!(output.contains("existing-post-commit-out"), "existing hook stdout missing: {output}");
    assert!(output.contains("existing-post-commit-err"), "existing hook stderr missing: {output}");
    let at_original = fs::read_to_string(repo.join("authorship-at-original")).expect("read authorship ordering marker");
    assert_eq!(at_original.trim(), "absent", "authorship must be recorded after the existing post-commit hook");
    let commit = head(repo);
    let note = git(repo, &["notes", "--ref=refs/notes/authorship", "show", &commit]);
    let note_text = String::from_utf8_lossy(&note.stdout).into_owned();
    assert!(note.status.success(), "post-commit authorship note missing: {}", text(&note));
    assert!(note_text.contains("\"model\":\"model\""), "authorship note: {note_text}");
}

// The unified pre-commit hook must preserve an existing hook's authority: its
// stdout/stderr and exact exit status survive, and its failure stops the commit
// without running git-flow's notice or capture work.
#[cfg(unix)]
#[test]
fn coordination_pre_commit_chains_original_failure_without_running_notice() {
    let directory = repository();
    let repo = directory.path();
    let existing = install_existing_hook(
        repo,
        "pre-commit",
        "#!/bin/sh\n\
         printf 'original-pre-commit-out\\n'\n\
         printf 'original-pre-commit-err\\n' >&2\n\
         exit 9\n",
    );
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    ok(&git_flow(repo, &["agents", "hook", "install"]));
    assert!(repo.join(".git/hooks/pre-commit.pre-git-flow").is_file());
    ok(&git_flow(repo, &["messages", "send", "--branch", "develop", "Should not print after failure"]));
    let before = head(repo);
    fs::write(repo.join("blocked.txt"), "blocked\n").expect("write blocked change");
    ok(&git(repo, &["add", "blocked.txt"]));
    let committed = git_attempt(repo, &["commit", "-m", "blocked by original pre-commit"], &[]);
    let output = text(&committed);
    assert!(!committed.status.success(), "existing pre-commit failure must block the commit: {output}");
    assert!(output.contains("original-pre-commit-out"), "existing hook stdout missing: {output}");
    assert!(output.contains("original-pre-commit-err"), "existing hook stderr missing: {output}");
    assert!(!output.contains("Should not print after failure"), "coordination notice ran after hook failure: {output}");
    assert_eq!(head(repo), before, "a blocked commit must not move HEAD");

    let direct = Command::new(&existing).output().expect("run installed pre-commit hook");
    assert_eq!(
        direct.status.code(),
        Some(9),
        "installed hook must preserve the original exit status: {}",
        text(&direct)
    );
    assert!(text(&direct).contains("original-pre-commit-out"));
    assert!(text(&direct).contains("original-pre-commit-err"));
}

// A configured core.hooksPath must receive every installed launcher and its
// recorded executable path, and Git must execute those launchers from a linked
// worktree as well, so init and coordination hooks keep working outside the
// default .git/hooks directory.
#[test]
fn hooks_use_custom_core_hooks_path_in_main_repository_and_linked_worktree() {
    let directory = repository();
    let repo = directory.path();
    let custom_parent = tempfile::tempdir().expect("create custom hooks parent");
    let custom_hooks = custom_parent.path().join("custom hooks");
    git(repo, &["config", "core.hooksPath", custom_hooks.to_str().expect("UTF-8 custom hooks path")]);
    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    for hook in ["pre-commit", "prepare-commit-msg", "commit-msg", "post-commit", "pre-push"] {
        assert!(custom_hooks.join(hook).is_file(), "missing custom hook {hook}");
        assert!(custom_hooks.join(format!("{hook}.git-flow-executable")).is_file(), "missing record for {hook}");
    }
    assert!(!repo.join(".git/hooks/commit-msg").exists(), "custom hooksPath must be used instead of .git/hooks");

    git(repo, &["config", "gitflow.authorship.model", "test/model"]);
    ok(&git_flow(repo, &["feature", "start", "custom", "--worktree", "--no-fetch", "--no-note"]));
    let worktree = repo.join(".worktrees/feature/custom");
    ok(&git_flow(repo, &["messages", "send", "--branch", "feature/custom", "Custom hook notice"]));
    let data_home = tempfile::tempdir().expect("create data home");
    let data_home_path = data_home.path().to_str().expect("UTF-8 data home");
    fs::write(worktree.join("change.txt"), "change\n").expect("write worktree change");
    ok(&git(&worktree, &["add", "change.txt"]));
    let committed =
        git_with_env(&worktree, &["commit", "-m", "feat: custom hooks path"], &[("XDG_DATA_HOME", data_home_path)]);
    let output = text(&committed);
    assert!(committed.status.success(), "worktree commit with custom hooksPath failed: {output}");
    assert!(output.contains("1 pending message for branch 'feature/custom'"), "commit-msg hook did not run: {output}");
    assert!(output.contains("Custom hook notice"), "notice body missing: {output}");
    let commit = head(&worktree);
    let note = git(repo, &["notes", "--ref=refs/notes/authorship", "show", &commit]);
    let note_text = String::from_utf8_lossy(&note.stdout).into_owned();
    assert!(note.status.success(), "post-commit authorship note missing: {}", text(&note));
    assert!(note_text.contains("\"provider\":\"test\""), "authorship note: {note_text}");
    assert!(note_text.contains("\"model\":\"model\""), "authorship note: {note_text}");

    ok(&git_flow(repo, &["agents", "hook", "install"]));
    assert!(custom_hooks.join("pre-commit").is_file(), "pre-commit hook must use custom hooksPath");
    assert!(custom_hooks.join("pre-commit.git-flow-executable").is_file());
    ok(&git_flow(repo, &["agents", "hook", "uninstall"]));
    assert!(!custom_hooks.join("pre-commit").exists());
    assert!(!custom_hooks.join("pre-commit.git-flow-executable").exists());
}

// Repositories initialized before the unified hook used the opt-in
// coordination launcher with its own backup name. Re-running init must migrate
// that original user hook to the canonical backup, run it once (never
// recursively through the legacy launcher), and remove the legacy backup name.
#[cfg(unix)]
#[test]
fn init_migrates_legacy_coordination_pre_commit_and_runs_original_once() {
    let directory = repository();
    let repo = directory.path();
    let existing = install_existing_hook(
        repo,
        "pre-commit",
        "#!/bin/sh\nprintf 'legacy-original-ran\\n'\nprintf 'legacy-original-ran\\n' >> \"$(git rev-parse --show-toplevel)/legacy-count\"\n",
    );
    let hooks = repo.join(".git/hooks");
    let legacy_backup = hooks.join("pre-commit.pre-git-flow-coordination");
    fs::rename(&existing, &legacy_backup).expect("move original to legacy backup");
    let legacy_script = "#!/bin/sh\n\
        # git-flow coordination hook (managed by 'git flow agents hook install')\n\
        exec \"$(dirname \"$0\")/../..\"/fake-git-flow hook pre-commit-coordination pre-commit.pre-git-flow-coordination \"$0\" \"$@\"\n";
    fs::write(&existing, legacy_script).expect("write legacy managed hook");
    make_executable(&existing);

    ok(&git_flow(repo, &["init", "--defaults", "--no-skills"]));
    assert!(hooks.join("pre-commit.pre-git-flow").is_file(), "original hook must use canonical backup");
    assert!(!legacy_backup.exists(), "legacy backup must be migrated");
    let installed = fs::read_to_string(&existing).expect("read installed pre-commit hook");
    assert!(installed.contains("# git-flow provenance hook"));

    fs::write(repo.join("legacy.txt"), "legacy\n").expect("write change");
    ok(&git(repo, &["add", "legacy.txt"]));
    let committed = git_attempt(repo, &["commit", "-m", "feat: migrated legacy hook"], &[]);
    let output = text(&committed);
    assert!(committed.status.success(), "commit failed: {output}");
    assert_eq!(
        fs::read_to_string(repo.join("legacy-count")).expect("read original hook count").lines().count(),
        1,
        "migrated original hook must run exactly once: {output}"
    );
}

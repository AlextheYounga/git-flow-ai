use std::ffi;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use crate::chronology::newest_first;

mod merge;
mod notes;
mod release;
pub(crate) mod sync;
mod worktree;

pub(crate) use notes::is_branch_note_anchor;
pub(crate) use sync::{BranchSyncStatus, FetchBranchError};
pub(crate) use worktree::same_path;

pub(crate) const COMMIT_NOTES_REF: &str = "refs/notes/commits";

#[derive(Clone, Debug)]
pub(crate) struct BranchSummary {
    pub name: String,
    pub last_commit_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConfigScope {
    Default,
    Local,
    Global,
    System,
    File(PathBuf),
}

fn output_at<I, S>(directory: &Path, args: I) -> Result<Output, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<ffi::OsStr>,
{
    Command::new("git")
        .args(args)
        .current_dir(directory)
        .output()
        .map_err(|error| format!("could not run git: {error}"))
}

/// Run Git in an explicit worktree directory without inheriting repository
/// selection variables from the caller. Git exports `GIT_DIR` and related
/// variables to hooks; without clearing them, `git -C <other-worktree>` would
/// inspect the hook's repository instead of the target worktree.
pub(crate) fn output_in_worktree<I, S>(directory: &Path, args: I) -> Result<Output, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<ffi::OsStr>,
{
    let mut command = Command::new("git");
    command.args(args).current_dir(directory);
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_PREFIX",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        command.env_remove(variable);
    }
    command.output().map_err(|error| format!("could not run git: {error}"))
}

pub(crate) fn output_detail(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        return stderr.trim().to_owned();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stdout.trim().is_empty() {
        return stdout.trim().to_owned();
    }

    match output.status.code() {
        Some(code) => format!("git exited with status {code}"),
        None => "git was terminated by a signal".to_owned(),
    }
}

fn scope_args(scope: &ConfigScope) -> Vec<OsString> {
    match scope {
        ConfigScope::Default => Vec::new(),
        ConfigScope::Local => vec!["--local".into()],
        ConfigScope::Global => vec!["--global".into()],
        ConfigScope::System => vec!["--system".into()],
        ConfigScope::File(path) => vec!["--file".into(), path.as_os_str().to_owned()],
    }
}

pub fn read_config(directory: &Path, key: &str, scope: &ConfigScope) -> Result<Option<String>, String> {
    let mut args = vec![OsString::from("config")];
    args.extend(scope_args(scope));
    args.push("--get".into());
    args.push(key.into());

    let output = output_at(directory, args)?;
    if output.status.success() {
        return Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()));
    }
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    Err(output_detail(&output))
}

pub fn read_config_values(directory: &Path, key: &str, scope: &ConfigScope) -> Result<Vec<String>, String> {
    let mut args = vec![OsString::from("config")];
    args.extend(scope_args(scope));
    args.push("--null".into());
    args.push("--get-all".into());
    args.push(key.into());

    let output = output_at(directory, args)?;
    if output.status.code() == Some(1) {
        return Ok(Vec::new());
    }
    if !output.status.success() {
        return Err(output_detail(&output));
    }
    Ok(String::from_utf8_lossy(&output.stdout).split_terminator('\0').map(str::to_owned).collect())
}

pub fn write_config(directory: &Path, key: &str, value: &str, scope: &ConfigScope) -> Result<(), String> {
    let mut args = vec![OsString::from("config")];
    args.extend(scope_args(scope));
    args.push(key.into());
    args.push(value.into());

    let output = output_at(directory, args)?;
    if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
}

pub fn add_config(directory: &Path, key: &str, value: &str, scope: &ConfigScope) -> Result<(), String> {
    let mut args = vec![OsString::from("config")];
    args.extend(scope_args(scope));
    args.push("--add".into());
    args.push(key.into());
    args.push(value.into());

    let output = output_at(directory, args)?;
    if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
}

pub fn unset_config(directory: &Path, key: &str, scope: &ConfigScope) -> Result<(), String> {
    let mut args = vec![OsString::from("config")];
    args.extend(scope_args(scope));
    args.push("--unset-all".into());
    args.push(key.into());

    let output = output_at(directory, args)?;
    if output.status.success() || output.status.code() == Some(5) { Ok(()) } else { Err(output_detail(&output)) }
}

pub fn base_branch_key(branch: &str) -> String {
    format!("gitflow.branch.{branch}.base")
}

pub fn move_config_local(directory: &Path, old_key: &str, new_key: &str) -> Result<(), String> {
    if old_key == new_key {
        return Ok(());
    }

    let values = read_config_values(directory, old_key, &ConfigScope::Local)?;
    if values.len() > 1 {
        return Err(format!("local git config {old_key} has {} values; expected one", values.len()));
    }
    let Some(value) = values.first() else {
        return unset_config(directory, new_key, &ConfigScope::Local);
    };

    unset_config(directory, new_key, &ConfigScope::Local)?;
    write_config(directory, new_key, value, &ConfigScope::Local)?;
    unset_config(directory, old_key, &ConfigScope::Local)
}

pub fn unset_config_if_present(directory: &Path, key: &str) -> Result<(), String> {
    let values = read_config_values(directory, key, &ConfigScope::Local)?;
    match values.len() {
        0 => Ok(()),
        1 => unset_config(directory, key, &ConfigScope::Local),
        count => Err(format!("local git config {key} has {count} values; expected one")),
    }
}

pub fn read_config_entries(
    directory: &Path,
    pattern: &str,
    scope: &ConfigScope,
) -> Result<Vec<(String, String)>, String> {
    let mut args = vec![OsString::from("config")];
    args.extend(scope_args(scope));
    args.push("--null".into());
    args.push("--get-regexp".into());
    args.push(pattern.into());

    let output = output_at(directory, args)?;
    if output.status.code() == Some(1) {
        return Ok(Vec::new());
    }
    if !output.status.success() {
        return Err(output_detail(&output));
    }

    let contents = String::from_utf8_lossy(&output.stdout);
    Ok(contents
        .split('\0')
        .filter(|record| !record.is_empty())
        .map(|record| {
            let (key, value) = record.split_once('\n').unwrap_or((record, ""));
            (key.to_owned(), value.to_owned())
        })
        .collect())
}

#[derive(Clone, Debug)]
pub struct Repo {
    work_tree: PathBuf,
    git_dir: PathBuf,
    bare: bool,
}

impl Repo {
    pub fn open(directory: &Path) -> Result<Self, String> {
        let output = output_at(directory, ["rev-parse", "--show-toplevel", "--absolute-git-dir"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }

        let values: Vec<_> = String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect();
        let work_tree = values.first().ok_or_else(|| "git did not report a work-tree path".to_owned())?;
        let git_dir = values.get(1).ok_or_else(|| "git did not report an absolute Git directory".to_owned())?;

        Ok(Self { work_tree: PathBuf::from(work_tree), git_dir: PathBuf::from(git_dir), bare: false })
    }

    pub(crate) fn open_bare(directory: &Path) -> Result<Self, String> {
        let output = output_at(directory, ["rev-parse", "--is-bare-repository", "--absolute-git-dir"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        let values: Vec<_> = String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect();
        let is_bare = values.first().ok_or_else(|| "git did not report whether the repository is bare".to_owned())?;
        if is_bare != "true" {
            return Err("repository is not bare".to_owned());
        }
        let git_dir = values.get(1).ok_or_else(|| "git did not report an absolute Git directory".to_owned())?;
        let git_dir = PathBuf::from(git_dir);
        Ok(Self { work_tree: git_dir.clone(), git_dir, bare: true })
    }

    pub(crate) fn is_bare(&self) -> bool {
        self.bare
    }

    pub fn work_tree(&self) -> &Path {
        &self.work_tree
    }

    pub fn git_dir(&self) -> &Path {
        &self.git_dir
    }

    pub fn common_git_dir(&self) -> Result<PathBuf, String> {
        let output = self.output(["rev-parse", "--git-common-dir"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
        Ok(if path.is_absolute() { path } else { self.work_tree.join(path) })
    }

    pub(crate) fn hooks_dir(&self) -> Result<PathBuf, String> {
        let output = self.output(["rev-parse", "--git-path", "hooks"])?;
        if output.status.success() {
            let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
            return Ok(if path.is_absolute() { path } else { self.work_tree.join(path) });
        }
        Ok(self.common_git_dir()?.join("hooks"))
    }

    pub(crate) fn interpret_trailers(&self, message: &str, trailers: &[String]) -> Result<String, String> {
        if trailers.is_empty() {
            return Ok(message.to_owned());
        }
        let mut args = vec!["interpret-trailers".to_owned()];
        for trailer in trailers {
            args.push("--trailer".to_owned());
            args.push(trailer.clone());
        }
        let output = self.output_with_input(args, message.as_bytes())?;
        if !output.status.success() {
            return Err(format!("interpret commit trailers: {}", output_detail(&output)));
        }
        String::from_utf8(output.stdout).map_err(|_| "interpret commit trailers returned non-UTF-8 output".to_owned())
    }

    pub(crate) fn output<I, S>(&self, args: I) -> Result<Output, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<ffi::OsStr>,
    {
        output_at(&self.work_tree, args)
    }

    pub(crate) fn output_with_input<I, S>(&self, args: I, input: &[u8]) -> Result<Output, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<ffi::OsStr>,
    {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let mut child = Command::new("git")
            .args(args)
            .current_dir(&self.work_tree)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("could not run git: {error}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input).map_err(|error| format!("could not write to git: {error}"))?;
        }
        child.wait_with_output().map_err(|error| format!("could not run git: {error}"))
    }

    pub fn has_commits(&self) -> Result<bool, String> {
        let output = self.output(["rev-parse", "--verify", "HEAD"])?;
        Ok(output.status.success())
    }

    pub fn has_user_identity(&self) -> Result<bool, String> {
        for key in ["user.name", "user.email"] {
            let value = read_config(&self.work_tree, key, &ConfigScope::Default)?;
            if value.is_none_or(|value| value.trim().is_empty()) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn current_branch(&self) -> Result<Option<String>, String> {
        if !self.has_commits()? {
            return Ok(None);
        }

        let output = self.output(["rev-parse", "--abbrev-ref", "HEAD"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()))
    }

    pub fn branch_exists(&self, name: &str) -> Result<bool, String> {
        let reference = format!("refs/heads/{name}");
        let output = self.output(["show-ref", "--verify", "--quiet", &reference])?;
        Ok(output.status.success())
    }

    pub fn local_branches(&self) -> Result<Vec<String>, String> {
        let output = self.output(["branch", "--format=%(refname:short)"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        Ok(String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect())
    }

    pub(crate) fn local_branch_summaries(&self) -> Result<Vec<BranchSummary>, String> {
        let output =
            self.output(["for-each-ref", "--format=%(refname:short)%00%(committerdate:unix)", "refs/heads"])?;
        if !output.status.success() {
            return Err(format!("list branches: {}", output_detail(&output)));
        }
        let stdout = String::from_utf8(output.stdout).map_err(|_| "list branches: git output is not UTF-8")?;
        let mut branches = Vec::new();
        for line in stdout.lines() {
            let Some((name, timestamp)) = line.split_once('\0') else {
                return Err(format!("list branches: unexpected output line '{line}'"));
            };
            let last_commit_at =
                timestamp.parse::<i64>().map_err(|_| format!("list branches: invalid commit time '{timestamp}'"))?;
            branches.push(BranchSummary { name: name.to_owned(), last_commit_at });
        }
        newest_first(&mut branches, |branch| Some(branch.last_commit_at), |left, right| left.name.cmp(&right.name));
        Ok(branches)
    }

    pub fn ref_exists(&self, reference: &str) -> Result<bool, String> {
        let revision = format!("{reference}^{{commit}}");
        let output = self.output(["rev-parse", "--verify", "--quiet", "--end-of-options", &revision])?;
        Ok(output.status.success())
    }

    pub fn remote_exists(&self, remote: &str) -> Result<bool, String> {
        let output = self.output(["remote", "get-url", remote])?;
        Ok(output.status.success())
    }

    pub fn remote_branch_exists(&self, remote: &str, branch: &str) -> Result<bool, String> {
        let reference = format!("refs/heads/{branch}");
        let output = self.output(["ls-remote", "--exit-code", "--heads", remote, &reference])?;
        match output.status.code() {
            Some(0) => Ok(!output.stdout.is_empty()),
            Some(2) => Ok(false),
            _ => Err(output_detail(&output)),
        }
    }

    pub fn tracking_branch(&self, branch: &str) -> Result<Option<String>, String> {
        let reference = format!("{branch}@{{upstream}}");
        let output = self.output(["rev-parse", "--abbrev-ref", &reference])?;
        if output.status.success() {
            let tracking = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            return Ok((!tracking.is_empty()).then_some(tracking));
        }

        let detail = output_detail(&output);
        if detail.contains("no upstream configured")
            || detail.contains("does not have any upstream")
            || detail.contains("no upstream")
        {
            Ok(None)
        } else {
            Err(detail)
        }
    }

    pub fn is_ancestor(&self, ancestor: &str, descendant: &str) -> Result<bool, String> {
        let output = self.output(["merge-base", "--is-ancestor", ancestor, descendant])?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(output_detail(&output)),
        }
    }

    pub fn ensure_branch_merged(&self, branch: &str) -> Result<(), String> {
        let merge_target = match self.tracking_branch(branch)? {
            Some(tracking) => tracking,
            None => self.current_branch()?.ok_or_else(|| "no current branch".to_owned())?,
        };
        if !self.is_ancestor(branch, &merge_target)? {
            return Err(format!(
                "the branch is not fully merged into '{merge_target}'; use --force to delete it anyway"
            ));
        }
        Ok(())
    }

    pub fn fetch(&self, remote: &str) -> Result<(), String> {
        let output = self.output(["fetch", "--", remote])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("failed to fetch from remote '{remote}': {}", output_detail(&output)))
        }
    }

    pub fn push_branch(&self, remote: &str, branch: &str, push_options: &[String]) -> Result<(), String> {
        let mut args = vec![OsString::from("push"), OsString::from("--set-upstream"), OsString::from(remote)];
        args.extend(push_options.iter().map(|option| OsString::from(format!("--push-option={option}"))));
        args.push(OsString::from(branch));

        let output = self.output(args)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("failed to push branch '{branch}' to '{remote}': {}", output_detail(&output)))
        }
    }

    pub fn push_ref(&self, remote: &str, reference: &str) -> Result<(), String> {
        let output = self.output(["push", "--", remote, reference])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("failed to push ref '{reference}' to '{remote}': {}", output_detail(&output)))
        }
    }

    pub fn delete_branch(&self, branch: &str, force: bool) -> Result<(), String> {
        let flag = if force { "-D" } else { "-d" };
        let output = self.output(["branch", flag, branch])?;
        if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
    }

    pub fn delete_remote_branch(&self, remote: &str, branch: &str) -> Result<(), String> {
        let refspec = format!(":{branch}");
        let output = self.output(["push", remote, &refspec])?;
        if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
    }

    pub fn create_tracking_branch(&self, local_branch: &str, remote: &str, remote_branch: &str) -> Result<(), String> {
        let remote_ref = format!("{remote}/{remote_branch}");
        let output = self.output(["checkout", "-b", local_branch, "--track", &remote_ref])?;
        if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
    }

    pub fn rename_branch(&self, old_name: &str, new_name: &str) -> Result<(), String> {
        self.rename_branch_with_force(old_name, new_name, false)
    }

    pub fn rename_branch_force(&self, old_name: &str, new_name: &str) -> Result<(), String> {
        self.rename_branch_with_force(old_name, new_name, true)
    }

    fn rename_branch_with_force(&self, old_name: &str, new_name: &str, force: bool) -> Result<(), String> {
        let mut args = vec!["branch"];
        if force {
            args.push("--move");
            args.push("--force");
        } else {
            args.push("--move");
        }
        args.push(old_name);
        args.push(new_name);

        let output = self.output(args)?;
        if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
    }

    pub fn create_branch(&self, name: &str, start_point: &str) -> Result<(), String> {
        if !self.has_commits()? {
            let output = self.output(["commit", "--allow-empty", "-m", "Initial commit"])?;
            if !output.status.success() {
                return Err(output_detail(&output));
            }

            let output = self.output(["branch", "-m", name])?;
            return if output.status.success() { Ok(()) } else { Err(output_detail(&output)) };
        }

        let start_point =
            if start_point.is_empty() { self.current_branch()?.unwrap_or_default() } else { start_point.to_owned() };
        let output = self.output(["checkout", "-b", name, &start_point])?;
        if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
    }

    pub fn create_note_anchor(&self, branch: &str, template: Option<&Path>) -> Result<String, String> {
        let subject = format!("docs(git): note anchor for branch {branch}");
        let output = self.output(["commit", "--allow-empty", "--only", "-m", &subject])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }

        if let Some(template) = template {
            let args = vec![
                OsString::from("notes"),
                OsString::from("--ref=refs/notes/commits"),
                OsString::from("add"),
                OsString::from("-F"),
                template.as_os_str().to_owned(),
                OsString::from("HEAD"),
            ];
            let output = self.output(args)?;
            if !output.status.success() {
                return Err(format!("failed to attach note template: {}", output_detail(&output)));
            }
        }
        self.commit_id("HEAD")
    }

    pub fn checkout(&self, branch: &str) -> Result<(), String> {
        let output = self.output(["checkout", branch])?;
        if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
    }

    pub fn create_branch_without_checkout(&self, name: &str, start_point: &str) -> Result<(), String> {
        let output = self.output(["branch", name, start_point])?;
        if output.status.success() { Ok(()) } else { Err(output_detail(&output)) }
    }
}

pub fn branch_name_is_valid(directory: &Path, name: &str) -> Result<bool, String> {
    let output = output_at(directory, ["check-ref-format", "--branch", name])?;
    Ok(output.status.success())
}

pub fn unset_config_section(directory: &Path, section: &str, scope: &ConfigScope) -> Result<(), String> {
    let mut args = vec![OsString::from("config")];
    args.extend(scope_args(scope));
    args.push("--remove-section".into());
    args.push(section.into());

    let output = output_at(directory, args)?;
    if output.status.success() || output.status.code() == Some(5) { Ok(()) } else { Err(output_detail(&output)) }
}

pub fn init_repository(directory: &Path, initial_branch: &str) -> Result<String, String> {
    let initial_branch = format!("--initial-branch={initial_branch}");
    let output = output_at(directory, ["init", &initial_branch])?;
    if output.status.success() {
        let mut message = String::from_utf8_lossy(&output.stdout).into_owned();
        message.push_str(&String::from_utf8_lossy(&output.stderr));
        Ok(message.trim().to_owned())
    } else {
        Err(output_detail(&output))
    }
}

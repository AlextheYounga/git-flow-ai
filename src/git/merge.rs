use std::{ffi::OsString, path::Path, process::Command};

use super::{Repo, output_detail};

impl Repo {
    pub fn merge_branch(&self, parent: &str) -> Result<(), String> {
        self.run_success("merge", ["merge", "--no-ff", "--no-edit", parent])
    }

    pub fn rebase_branch(&self, parent: &str) -> Result<(), String> {
        self.run_success("rebase", ["rebase", parent])
    }

    pub fn squash_merge_branch(&self, parent: &str) -> Result<(), String> {
        self.run_success("squash merge", ["merge", "--squash", parent])?;
        let message = format!("Squashed commit of branch '{parent}'");
        self.run_success("commit squash merge", ["commit", "-m", &message])
    }

    pub fn merge_ref(
        &self,
        branch: &str,
        no_fast_forward: bool,
        require_fast_forward: bool,
        message: Option<&str>,
    ) -> Result<(), String> {
        let mut args = vec!["merge".to_owned(), "--no-edit".to_owned()];
        if require_fast_forward {
            args.push("--ff-only".to_owned());
        } else if no_fast_forward {
            args.push("--no-ff".to_owned());
        }
        if let Some(message) = message {
            args.push("-m".to_owned());
            args.push(message.to_owned());
        }
        args.push(branch.to_owned());
        self.run_success("merge branch", args)
    }

    pub fn squash_merge_with_message(&self, branch: &str, message: &str) -> Result<(), String> {
        self.run_success("squash merge", ["merge", "--squash", branch])?;
        self.run_success("commit squash merge", ["commit", "-m", message])
    }

    pub fn squash_merge_allow_empty_with_message(
        &self,
        branch: &str,
        message: &str,
    ) -> Result<(), String> {
        self.run_success("squash merge", ["merge", "--squash", branch])?;
        self.run_success(
            "commit squash merge",
            ["commit", "--allow-empty", "-m", message],
        )
    }

    pub fn rebase_with_options(&self, parent: &str, preserve_merges: bool) -> Result<(), String> {
        if preserve_merges {
            self.run_success("rebase", ["rebase", "--rebase-merges", parent])
        } else {
            self.rebase_branch(parent)
        }
    }

    pub fn fetch_refspec(&self, remote: &str, refspec: &str) -> Result<(), String> {
        let output = self.output(["fetch", "--", remote, refspec])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "fetch from remote '{remote}': {}",
                output_detail(&output)
            ))
        }
    }

    pub fn create_annotated_tag(
        &self,
        name: &str,
        message: &str,
        message_file: Option<&Path>,
        sign: bool,
        signing_key: &str,
    ) -> Result<(), String> {
        let tag_ref = format!("refs/tags/{name}");
        let existing = self.output(["show-ref", "--verify", "--quiet", &tag_ref])?;
        match existing.status.code() {
            Some(0) => return Ok(()),
            Some(1) => {}
            _ => return Err(output_detail(&existing)),
        }

        let mut args = vec![OsString::from("tag"), OsString::from("--annotate")];
        if sign || !signing_key.is_empty() {
            args.push(OsString::from("--sign"));
        }
        if !signing_key.is_empty() {
            args.push(OsString::from("--local-user"));
            args.push(OsString::from(signing_key));
        }
        args.push(OsString::from(name));
        if let Some(path) = message_file {
            args.push(OsString::from("--file"));
            args.push(path.as_os_str().to_owned());
        } else {
            args.push(OsString::from("--message"));
            args.push(OsString::from(message));
        }

        let output = self.output(args)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(output_detail(&output))
        }
    }

    pub fn has_unmerged_paths(&self) -> Result<bool, String> {
        let output = self.output(["diff", "--name-only", "--diff-filter=U"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        Ok(!output.stdout.is_empty())
    }

    pub fn is_merge_in_progress(&self) -> bool {
        self.git_dir.join("MERGE_HEAD").is_file()
    }

    pub fn is_rebase_in_progress(&self) -> bool {
        self.git_dir.join("rebase-merge").exists() || self.git_dir.join("rebase-apply").exists()
    }

    pub fn is_squash_merge_in_progress(&self) -> bool {
        self.git_dir.join("SQUASH_MSG").is_file() && !self.is_rebase_in_progress()
    }

    pub fn has_git_operation_in_progress(&self) -> bool {
        self.is_merge_in_progress()
            || self.is_rebase_in_progress()
            || self.is_squash_merge_in_progress()
    }

    pub fn commit_merge(&self) -> Result<(), String> {
        self.run_success("commit merge", ["commit", "--no-edit"])
    }

    pub fn commit_with_message(&self, message: &str) -> Result<(), String> {
        self.run_success("commit merge", ["commit", "-m", message])
    }

    pub fn commit_allow_empty_with_message(&self, message: &str) -> Result<(), String> {
        self.run_success("commit merge", ["commit", "--allow-empty", "-m", message])
    }

    pub fn continue_rebase(&self) -> Result<(), String> {
        let output = Command::new("git")
            .args(["rebase", "--continue"])
            .env("GIT_EDITOR", "true")
            .current_dir(&self.work_tree)
            .output()
            .map_err(|error| format!("could not run git: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("continue rebase: {}", output_detail(&output)))
        }
    }

    pub fn abort_merge(&self) -> Result<(), String> {
        self.run_success("abort merge", ["merge", "--abort"])
    }

    pub fn abort_rebase(&self) -> Result<(), String> {
        self.run_success("abort rebase", ["rebase", "--abort"])
    }

    pub fn abort_squash_merge(&self) -> Result<(), String> {
        self.run_success("abort squash merge", ["reset", "--merge"])
    }

    fn run_success<I, S>(&self, operation: &str, args: I) -> Result<(), String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        let output = self.output(args)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("{operation}: {}", output_detail(&output)))
        }
    }
}

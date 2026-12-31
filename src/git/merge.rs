use std::process::Command;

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

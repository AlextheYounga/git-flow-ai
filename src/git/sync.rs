use super::{ConfigScope, Repo, output_detail, read_config};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FetchBranchError {
    MissingRemoteRef,
    Failed(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BranchSyncStatus {
    Equal,
    Ahead,
    Behind,
    Diverged,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BranchComparison {
    pub(crate) tracking_branch: String,
    pub(crate) status: BranchSyncStatus,
    pub(crate) commit_count: usize,
}

impl Repo {
    pub(crate) fn fetch_branch(&self, remote: &str, branch: &str) -> Result<(), FetchBranchError> {
        let output = self
            .output(["fetch", remote, branch])
            .map_err(FetchBranchError::Failed)?;
        if output.status.success() {
            return Ok(());
        }

        let detail = output_detail(&output);
        match self.remote_branch_exists(remote, branch) {
            Ok(false) => Err(FetchBranchError::MissingRemoteRef),
            Ok(true) | Err(_) => Err(FetchBranchError::Failed(detail)),
        }
    }

    pub(crate) fn delete_remote_tracking_ref(
        &self,
        remote: &str,
        branch: &str,
    ) -> Result<(), String> {
        let reference = format!("refs/remotes/{remote}/{branch}");
        let output = self.output(["update-ref", "-d", &reference])?;
        if output.status.success() {
            Ok(())
        } else {
            Err(output_detail(&output))
        }
    }

    pub(crate) fn compare_branch_with_remote(
        &self,
        branch: &str,
    ) -> Result<Option<BranchComparison>, String> {
        let remote_key = format!("branch.{branch}.remote");
        if read_config(self.work_tree(), &remote_key, &ConfigScope::Default)?.is_none() {
            return Ok(None);
        }

        let upstream = format!("{branch}@{{upstream}}");
        let output = self.output(["rev-parse", "--abbrev-ref", &upstream])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        let tracking_branch = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        let comparison = format!("{branch}...{tracking_branch}");
        let output = self.output(["rev-list", "--left-right", "--count", &comparison])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }

        let counts: Vec<_> = String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .map(str::parse::<usize>)
            .collect::<Result<_, _>>()
            .map_err(|error| format!("could not parse branch sync counts: {error}"))?;
        let [ahead, behind] = counts.as_slice() else {
            return Err(format!(
                "unexpected branch sync count output: {}",
                String::from_utf8_lossy(&output.stdout).trim()
            ));
        };
        let (status, commit_count) = match (*ahead, *behind) {
            (0, 0) => (BranchSyncStatus::Equal, 0),
            (ahead, 0) => (BranchSyncStatus::Ahead, ahead),
            (0, behind) => (BranchSyncStatus::Behind, behind),
            (ahead, behind) => (BranchSyncStatus::Diverged, ahead + behind),
        };
        Ok(Some(BranchComparison {
            tracking_branch,
            status,
            commit_count,
        }))
    }
}

use crate::{git::Repo, provenance};

pub(crate) struct CommitBinding {
    pub commit: String,
    pub parents: Vec<String>,
    pub message: String,
}

pub(crate) fn commit_info(repo: &Repo, reference: &str) -> Option<CommitBinding> {
    let output = repo.output(["rev-list", "--parents", "-n", "1", reference]).ok()?;
    if !output.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&output.stdout);
    let fields: Vec<&str> = line.split_whitespace().collect();
    let commit = (*fields.first()?).to_owned();
    let parents = fields.iter().skip(1).map(|parent| (*parent).to_owned()).collect();
    let message = provenance::commit_message(repo, &commit).ok()?;
    Some(CommitBinding { commit, parents, message })
}

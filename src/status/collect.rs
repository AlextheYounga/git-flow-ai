use std::collections::BTreeSet;
use std::path::Path;

use crate::{
    config::Config,
    errors::FlowError,
    git::{Repo, same_path},
    worktree,
};

use super::{
    assessment, git_info,
    model::{
        BaseSection, BranchSection, ChangesSection, CheckoutSection, OperationSection, StatusOutput, UpstreamSection,
    },
    social,
};

pub(crate) fn collect(
    directory: &Path,
    repo: &Repo,
    config: &Config,
    requested: Option<&str>,
) -> Result<StatusOutput, FlowError> {
    let current = repo.current_branch().map_err(|error| FlowError::git("get current branch", error))?;
    let current_branch = current.filter(|branch| branch != "HEAD");
    let detached = current_branch.is_none();
    let branch = match requested {
        Some(branch) => {
            if !repo.branch_exists(branch).map_err(|error| FlowError::git("check branch", error))? {
                return Err(FlowError::LocalBranchNotFound(branch.to_owned()));
            }
            Some(branch.to_owned())
        }
        None => current_branch,
    };
    let revision = branch.as_ref().map_or_else(|| "HEAD".to_owned(), |branch| format!("refs/heads/{branch}"));
    let (head, head_subject) =
        git_info::head_info(repo, &revision).map_err(|error| FlowError::git("read branch head", error))?;

    let mut flow_role = None;
    let mut topic_type = None;
    let mut parent = None;
    let mut start_point = None;
    let mut classification_detail = None;
    if let Some(name) = branch.as_deref() {
        if let Some(branch_config) =
            config.branches.get(name).filter(|branch_config| branch_config.branch_type == "base")
        {
            flow_role = Some("base".to_owned());
            parent = (!branch_config.parent.is_empty()).then(|| branch_config.parent.clone());
        } else {
            let matches = config
                .branches
                .iter()
                .filter(|(_, branch_config)| {
                    branch_config.branch_type == "topic"
                        && !branch_config.prefix.is_empty()
                        && name.starts_with(&branch_config.prefix)
                })
                .collect::<Vec<_>>();
            match matches.as_slice() {
                [(name, branch_config)] => {
                    flow_role = Some("topic".to_owned());
                    topic_type = Some((*name).clone());
                    parent = (!branch_config.parent.is_empty()).then(|| branch_config.parent.clone());
                    start_point = (!branch_config.start_point.is_empty())
                        .then(|| branch_config.start_point.clone())
                        .or_else(|| parent.clone());
                }
                [] => flow_role = Some("unclassified".to_owned()),
                _ => {
                    flow_role = Some("unclassified".to_owned());
                    classification_detail = Some(format!(
                        "branch matches multiple topic prefixes: {}",
                        matches.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ")
                    ));
                }
            }
        }
    }

    let managed = worktree::managed_branches(repo).unwrap_or_default();
    let managed = managed.into_iter().collect::<BTreeSet<_>>();
    let checkout = read_checkout(repo, branch.as_deref(), &managed);
    let (changes, operation) = if checkout.present == Some(true) {
        let path = checkout.path.as_deref().map(Path::new);
        match path {
            Some(path) => {
                let changes = git_info::read_changes(path).unwrap_or_else(|error| ChangesSection {
                    state: "unavailable".to_owned(),
                    detail: Some(error),
                    ..ChangesSection::default()
                });
                let operation = Repo::open(path).map_or_else(
                    |error| OperationSection {
                        state: "unavailable".to_owned(),
                        detail: Some(error),
                        ..OperationSection::default()
                    },
                    |checkout_repo| git_info::read_operation(&checkout_repo),
                );
                (changes, operation)
            }
            None => (unavailable_changes("no worktree path"), unavailable_operation("no worktree path")),
        }
    } else if checkout.state == "not_checked_out" {
        (unavailable_changes("branch is not checked out"), unavailable_operation("branch is not checked out"))
    } else {
        (unavailable_changes("worktree is unavailable"), unavailable_operation("worktree is unavailable"))
    };

    let base = read_base(repo, &branch, flow_role.as_deref(), parent, start_point, classification_detail);
    let upstream = read_upstream(repo, &branch, &config.remote);
    let context = git_info::read_context(repo, branch.as_deref());
    let messages = social::read_messages(repo, branch.as_deref());
    let (participants, all_participants) = social::read_participants(repo);
    let worktrees = social::read_worktrees(repo, &all_participants);
    let skills = social::read_skills(repo);

    let branch_section = BranchSection {
        state: "available".to_owned(),
        name: branch.clone(),
        detached: branch.is_none() && detached,
        flow_role,
        topic_type,
        head: Some(head),
        head_subject: Some(head_subject),
        checkout,
        changes,
        operation,
        detail: None,
    };
    let mut output = StatusOutput::new(branch_section);
    output.base = base;
    output.upstream = upstream;
    output.context = context;
    output.messages = messages;
    output.participants = participants;
    output.worktrees = worktrees;
    output.skills = skills;
    output.attention.extend(social::shared_config_attention(directory, repo));
    assessment::finalize(&mut output, branch.is_some());
    Ok(output)
}

fn read_checkout(repo: &Repo, branch: Option<&str>, managed: &BTreeSet<String>) -> CheckoutSection {
    let listed = match repo.list_worktrees() {
        Ok(listed) => listed,
        Err(error) => {
            return CheckoutSection {
                state: "unavailable".to_owned(),
                detail: Some(error),
                ..CheckoutSection::default()
            };
        }
    };
    let entry = match branch {
        Some(branch) => listed.into_iter().find(|entry| entry.branch == branch),
        None => listed.into_iter().find(|entry| same_path(&entry.path, repo.work_tree())),
    };
    let Some(entry) = entry else {
        return CheckoutSection {
            state: "not_checked_out".to_owned(),
            detail: Some("branch is not checked out".to_owned()),
            ..CheckoutSection::default()
        };
    };
    let present = match worktree::is_present(&entry.path) {
        Ok(present) => Some(present),
        Err(error) => {
            return CheckoutSection {
                state: "missing".to_owned(),
                path: Some(entry.path.display().to_string()),
                managed: branch.map(|branch| managed.contains(branch)),
                main: Some(entry.main),
                detail: Some(error),
                ..CheckoutSection::default()
            };
        }
    };
    let state = if present == Some(false) {
        "missing"
    } else if same_path(&entry.path, repo.work_tree()) {
        "current"
    } else {
        "other_worktree"
    };
    CheckoutSection {
        state: state.to_owned(),
        path: Some(entry.path.display().to_string()),
        present,
        managed: branch.map(|branch| managed.contains(branch)),
        main: Some(entry.main),
        detail: if state == "missing" { Some("worktree directory is missing".to_owned()) } else { None },
    }
}

fn read_base(
    repo: &Repo,
    branch: &Option<String>,
    flow_role: Option<&str>,
    parent: Option<String>,
    start_point: Option<String>,
    classification_detail: Option<String>,
) -> BaseSection {
    let Some(branch) = branch else {
        return BaseSection {
            state: "unavailable".to_owned(),
            detail: Some("detached HEAD has no configured base branch".to_owned()),
            ..BaseSection::default()
        };
    };
    let left = format!("refs/heads/{branch}");
    let Some(parent) = parent else {
        if flow_role == Some("base") {
            return BaseSection {
                state: "root".to_owned(),
                parent: None,
                start_point: None,
                detail: classification_detail,
                ..BaseSection::default()
            };
        }
        return BaseSection {
            state: "unclassified".to_owned(),
            parent: None,
            start_point: None,
            detail: classification_detail.or_else(|| Some("branch has no configured parent".to_owned())),
            ..BaseSection::default()
        };
    };
    let state = if repo.branch_exists(&parent).unwrap_or(false) { "configured" } else { "missing_parent" };
    let local = Some(git_info::compare_refs(repo, &left, &format!("refs/heads/{parent}"), "local_history"));
    let start_local = start_point
        .as_deref()
        .filter(|start| *start != parent)
        .map(|start| git_info::compare_refs(repo, &left, &format!("refs/heads/{start}"), "local_history"));
    let remote = match repo.tracking_branch(&parent) {
        Ok(Some(tracking)) => Some(git_info::compare_refs(repo, &left, &tracking, "remote_tracking_last_fetch")),
        Ok(None) => None,
        Err(error) => Some(super::model::RelationSection {
            state: "unavailable".to_owned(),
            source: "remote_tracking_last_fetch".to_owned(),
            detail: Some(error),
            ..super::model::RelationSection::default()
        }),
    };
    BaseSection {
        state: state.to_owned(),
        parent: Some(parent),
        start_point,
        local,
        start_local,
        remote,
        detail: classification_detail,
    }
}

fn read_upstream(repo: &Repo, branch: &Option<String>, remote: &str) -> UpstreamSection {
    let Some(branch) = branch else {
        return UpstreamSection {
            state: "unavailable".to_owned(),
            remote: remote.to_owned(),
            detail: Some("detached HEAD has no upstream".to_owned()),
            ..UpstreamSection::default()
        };
    };
    match repo.tracking_branch(branch) {
        Ok(Some(tracking)) => UpstreamSection {
            state: "configured".to_owned(),
            relation: Some(git_info::compare_refs(
                repo,
                &format!("refs/heads/{branch}"),
                &tracking,
                "remote_tracking_last_fetch",
            )),
            tracking_branch: Some(tracking),
            remote: remote.to_owned(),
            detail: None,
        },
        Ok(None) => UpstreamSection {
            state: "unconfigured".to_owned(),
            remote: remote.to_owned(),
            ..UpstreamSection::default()
        },
        Err(error) => UpstreamSection {
            state: "unavailable".to_owned(),
            remote: remote.to_owned(),
            detail: Some(error),
            ..UpstreamSection::default()
        },
    }
}

fn unavailable_changes(detail: &str) -> ChangesSection {
    ChangesSection { state: "unavailable".to_owned(), detail: Some(detail.to_owned()), ..ChangesSection::default() }
}

fn unavailable_operation(detail: &str) -> OperationSection {
    OperationSection { state: "unavailable".to_owned(), detail: Some(detail.to_owned()), ..OperationSection::default() }
}

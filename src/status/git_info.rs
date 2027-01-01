use std::path::Path;

use crate::{
    chronology::newest_first,
    git::{COMMIT_NOTES_REF, Repo, output_detail},
    workflow::state::{self, MergeState},
};

use super::model::{
    ChangeEntry, ChangesSection, CommitEntry, CommitList, ContextSection, DiffStat, NoteSection, OperationSection,
    RelationSection,
};

const MAX_CHANGE_ENTRIES: usize = 10;
const MAX_CONTEXT_COMMITS: usize = 8;
const MAX_NOTE_CHARS: usize = 1400;

pub(super) fn head_info(repo: &Repo, revision: &str) -> Result<(String, String), String> {
    let output = repo.output(["rev-parse", "--verify", &format!("{revision}^{{commit}}")])?;
    if !output.status.success() {
        return Err(output_detail(&output));
    }
    let head = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let output = repo.output(["log", "-1", "--format=%s", revision])?;
    if !output.status.success() {
        return Err(output_detail(&output));
    }
    let subject = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok((head, subject))
}

pub(super) fn compare_refs(repo: &Repo, left: &str, right: &str, source: &str) -> RelationSection {
    let mut relation = RelationSection {
        state: "unavailable".to_owned(),
        reference: Some(right.to_owned()),
        source: source.to_owned(),
        ..RelationSection::default()
    };
    let left_exists = match repo.ref_exists(left) {
        Ok(exists) => exists,
        Err(error) => {
            relation.detail = Some(error);
            return relation;
        }
    };
    let right_exists = match repo.ref_exists(right) {
        Ok(exists) => exists,
        Err(error) => {
            relation.detail = Some(error);
            return relation;
        }
    };
    if !left_exists || !right_exists {
        relation.state = "missing_ref".to_owned();
        relation.detail = Some(format!("reference '{left}' or '{right}' was not found"));
        return relation;
    }

    let range = format!("{left}...{right}");
    let counts = match repo.output(["rev-list", "--left-right", "--count", &range]) {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        Ok(output) => {
            relation.detail = Some(output_detail(&output));
            return relation;
        }
        Err(error) => {
            relation.detail = Some(error);
            return relation;
        }
    };
    let parsed = counts.split_whitespace().map(|value| value.parse::<usize>()).collect::<Result<Vec<_>, _>>();
    let [ahead, behind] = match parsed.as_deref() {
        Ok([ahead, behind]) => [*ahead, *behind],
        _ => {
            relation.detail = Some(format!("unexpected rev-list counts '{counts}'"));
            return relation;
        }
    };
    relation.ahead = Some(ahead);
    relation.behind = Some(behind);

    let merge = match repo.output(["merge-base", left, right]) {
        Ok(output) => output,
        Err(error) => {
            relation.detail = Some(error);
            return relation;
        }
    };
    if !merge.status.success() {
        if merge.status.code() == Some(1) {
            relation.state = "unrelated".to_owned();
            relation.includes_reference = Some(false);
        } else {
            relation.detail = Some(output_detail(&merge));
        }
        return relation;
    }
    relation.merge_base = Some(String::from_utf8_lossy(&merge.stdout).trim().to_owned());
    relation.includes_reference = match repo.is_ancestor(right, left) {
        Ok(includes) => Some(includes),
        Err(error) => {
            relation.detail = Some(error);
            return relation;
        }
    };
    relation.state = match (ahead, behind) {
        (0, 0) => "identical",
        (_, 0) => "ahead",
        (0, _) => "behind",
        (_, _) => "diverged",
    }
    .to_owned();
    relation
}

pub(super) fn read_changes(path: &Path) -> Result<ChangesSection, String> {
    let repo = Repo::open(path)?;
    let output = repo.output([
        "--no-optional-locks",
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--no-renames",
    ])?;
    if !output.status.success() {
        return Err(output_detail(&output));
    }
    let mut section = ChangesSection { state: "clean".to_owned(), ..ChangesSection::default() };
    for record in output.stdout.split(|byte| *byte == 0).filter(|record| !record.is_empty()) {
        if record.len() < 4 {
            return Err("git status returned an invalid entry".to_owned());
        }
        let index = char::from(record[0]);
        let worktree = char::from(record[1]);
        let path = String::from_utf8_lossy(&record[3..]).into_owned();
        let untracked = index == '?' && worktree == '?';
        let conflicted = matches!(
            (index, worktree),
            ('D', 'D') | ('A', 'U') | ('U', 'D') | ('U', 'A') | ('D', 'U') | ('A', 'A') | ('U', 'U')
        );
        section.total += 1;
        if conflicted {
            section.conflicts += 1;
        } else if untracked {
            section.untracked += 1;
        } else {
            if index != ' ' {
                section.staged += 1;
            }
            if worktree != ' ' {
                section.unstaged += 1;
            }
        }
        if section.entries.len() < MAX_CHANGE_ENTRIES {
            section.entries.push(ChangeEntry {
                path,
                index: index.to_string(),
                worktree: worktree.to_string(),
                conflicted,
            });
        }
    }
    section.returned = section.entries.len();
    section.truncated = section.total > section.returned;
    if section.total > 0 {
        section.state = "dirty".to_owned();
    }
    Ok(section)
}

/// Summarize tracked changes versus HEAD from machine-readable numstat
/// output (binary files count as files with no line changes). A repository
/// with no commits yet diffs against the empty tree, matching prompt tools.
pub(super) fn read_diff_stat(path: &Path) -> Result<DiffStat, String> {
    let repo = Repo::open(path)?;
    let base = if repo.has_commits()? {
        "HEAD".to_owned()
    } else {
        let output = repo.output(["hash-object", "-t", "tree", "/dev/null"])?;
        if !output.status.success() {
            return Err(output_detail(&output));
        }
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    let output = repo.output(["diff", "--numstat", "--no-ext-diff", &base])?;
    if !output.status.success() {
        return Err(output_detail(&output));
    }
    let mut stat = DiffStat::default();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split('\t');
        let (Some(insertions), Some(deletions)) = (fields.next(), fields.next()) else {
            continue;
        };
        stat.files += 1;
        stat.insertions += insertions.parse::<usize>().unwrap_or_default();
        stat.deletions += deletions.parse::<usize>().unwrap_or_default();
    }
    Ok(stat)
}

pub(super) fn read_operation(repo: &Repo) -> OperationSection {
    let git_operation = repo.worktree_operation_in_progress(repo.work_tree()).ok().flatten().map(str::to_owned);
    let stored = state::load(repo);
    let mut section = OperationSection { state: "none".to_owned(), git_operation, ..OperationSection::default() };
    match stored {
        Ok(Some(operation)) => apply_operation(&mut section, &operation),
        Ok(None) if section.git_operation.is_some() => {
            section.state = "in_progress".to_owned();
        }
        Ok(None) => {}
        Err(error) => {
            section.state = "unavailable".to_owned();
            section.detail = Some(error);
        }
    }
    section
}

fn apply_operation(section: &mut OperationSection, operation: &MergeState) {
    section.state = "in_progress".to_owned();
    section.action = Some(operation.action.clone());
    section.step = Some(operation.current_step.clone());
    section.branch_type = Some(operation.branch_type.clone());
    section.branch_name = Some(operation.branch_name.clone());
    section.target_branch =
        if operation.parent_branch.is_empty() { None } else { Some(operation.parent_branch.clone()) };
    section.child_branches.clone_from(&operation.child_branches);
    section.updated_branches.clone_from(&operation.updated_branches);
    if matches!(operation.action.as_str(), "update" | "integrate" | "finish") {
        let prefix = format!("git flow {}", operation.action);
        section.continue_command = Some(format!("{prefix} --continue"));
        section.abort_command = Some(format!("{prefix} --abort"));
    }
}

pub(super) fn read_context(repo: &Repo, branch: Option<&str>) -> ContextSection {
    let Some(branch) = branch else {
        return ContextSection {
            state: "unavailable".to_owned(),
            detail: Some("detached HEAD has no branch context".to_owned()),
            ..ContextSection::default()
        };
    };
    let anchor = match repo.branch_note_anchor(branch) {
        Ok(anchor) => anchor,
        Err(error) => {
            return ContextSection {
                state: "unavailable".to_owned(),
                detail: Some(error),
                ..ContextSection::default()
            };
        }
    };
    let mut section =
        ContextSection { state: "available".to_owned(), anchor: anchor.clone(), ..ContextSection::default() };
    match anchor.as_deref() {
        Some(anchor) => {
            let note_updated_at =
                repo.note_update_times(COMMIT_NOTES_REF).ok().and_then(|times| times.get(anchor).copied());
            section.note = match repo.read_note(COMMIT_NOTES_REF, anchor) {
                Ok(Some(content)) if !content.trim().is_empty() => {
                    let total_chars = content.chars().count();
                    let (content, truncated) = truncate_note(&content, MAX_NOTE_CHARS);
                    NoteSection {
                        state: "present".to_owned(),
                        content: Some(content),
                        total_chars,
                        truncated,
                        updated_at: note_updated_at,
                        detail: None,
                    }
                }
                Ok(Some(_)) | Ok(None) => NoteSection { state: "absent".to_owned(), ..NoteSection::default() },
                Err(error) => {
                    NoteSection { state: "unavailable".to_owned(), detail: Some(error), ..NoteSection::default() }
                }
            };
            section.commits = commits_after(repo, branch, anchor);
        }
        None => {
            section.note = NoteSection { state: "no_anchor".to_owned(), ..NoteSection::default() };
            section.commits = CommitList { state: "no_anchor".to_owned(), ..CommitList::default() };
        }
    }
    section
}

fn commits_after(repo: &Repo, branch: &str, anchor: &str) -> CommitList {
    let range = format!("{anchor}..refs/heads/{branch}");
    let output = match repo.output(["log", "--first-parent", "--format=%H%x00%ct%x00%s", &range]) {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            return CommitList {
                state: "unavailable".to_owned(),
                detail: Some(output_detail(&output)),
                ..CommitList::default()
            };
        }
        Err(error) => {
            return CommitList { state: "unavailable".to_owned(), detail: Some(error), ..CommitList::default() };
        }
    };
    let mut entries = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split('\0');
        let (Some(id), Some(timestamp), Some(subject)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        let Ok(timestamp) = timestamp.parse::<i64>() else {
            continue;
        };
        entries.push(CommitEntry {
            id: id.to_owned(),
            short_id: id.chars().take(7).collect(),
            timestamp,
            subject: subject.to_owned(),
        });
    }
    newest_first(&mut entries, |entry| Some(entry.timestamp), |left, right| left.id.cmp(&right.id));
    let total = entries.len();
    entries.truncate(MAX_CONTEXT_COMMITS);
    CommitList {
        state: "available".to_owned(),
        total,
        returned: entries.len(),
        truncated: total > entries.len(),
        entries,
        detail: None,
    }
}

fn truncate_note(text: &str, limit: usize) -> (String, bool) {
    let characters = text.chars().collect::<Vec<_>>();
    let total = characters.len();
    if total <= limit {
        return (text.to_owned(), false);
    }
    let head_length = 400.min(limit / 3);
    let tail_length = limit.saturating_sub(head_length + 80).max(1);
    let omitted = total.saturating_sub(head_length + tail_length);
    let marker = format!("\n… [{omitted} characters omitted] …\n");
    let head = characters[..head_length].iter().collect::<String>();
    let tail = characters[total - tail_length..].iter().collect::<String>();
    (format!("{head}{marker}{tail}"), true)
}

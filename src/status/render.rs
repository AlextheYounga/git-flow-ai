use std::fmt::Write as _;

use crate::chronology::format_timestamp;

use super::{
    human_coordination,
    model::{
        BaseSection, BranchSection, ChangesSection, ContextSection, RelationSection, StatusOutput, UpstreamSection,
    },
};

pub(crate) fn render_json(output: &StatusOutput) -> Result<String, String> {
    serde_json::to_string_pretty(output)
        .map(|json| format!("{json}\n"))
        .map_err(|error| format!("serialize status output: {error}"))
}

pub(crate) fn render_human(output: &StatusOutput) -> String {
    let mut text = String::new();
    let subject_repeated = output
        .context
        .commits
        .entries
        .first()
        .is_some_and(|entry| output.branch.head_subject.as_deref() == Some(entry.subject.as_str()));
    render_header(&mut text, &output.branch, &output.base, !subject_repeated);
    render_summary(&mut text, output);
    render_context(&mut text, &output.context);
    render_changes_detail(&mut text, &output.branch.changes);
    human_coordination::render_messages(&mut text, &output.messages);
    human_coordination::render_participants(&mut text, &output.participants);
    human_coordination::render_worktrees(&mut text, output);
    human_coordination::render_skills(&mut text, &output.skills);
    render_quiet_line(&mut text, output);
    text
}

fn render_header(text: &mut String, branch: &BranchSection, base: &BaseSection, show_subject: bool) {
    let name = branch.name.as_deref().unwrap_or("detached HEAD");
    let kind = branch.topic_type.as_deref().or(branch.flow_role.as_deref());
    let parent = base.parent.as_deref().filter(|parent| branch.name.as_deref() != Some(parent));
    let kind_text = match (kind, parent) {
        (Some(kind), Some(parent)) => format!(" ({kind} → {parent})"),
        (Some(kind), None) => format!(" ({kind})"),
        (None, Some(parent)) => format!(" (→ {parent})"),
        (None, None) => String::new(),
    };
    let head = branch.head.as_deref().map_or("unborn", short_id);
    let _ = writeln!(text, "{name}{kind_text} · {head}");
    if show_subject && let Some(subject) = branch.head_subject.as_deref().filter(|subject| !subject.is_empty()) {
        let _ = writeln!(text, "  {}", truncate(subject, 72));
    }
}

/// The summary answers, before any detail, whether anything needs attention,
/// whether an operation is paused, where the branch stands against its base
/// and upstream, whether the tree is dirty, and whether messages wait. Empty
/// facts stay out of the summary; the closing line reports them together.
fn render_summary(text: &mut String, output: &StatusOutput) {
    for item in &output.attention {
        let _ = writeln!(text, "⚠ {}", item.message);
    }
    render_operation(text, &output.branch);
    render_checkout_note(text, &output.branch);
    render_base_summary(text, &output.base);
    render_upstream_summary(text, &output.upstream);
    render_changes_summary(text, &output.branch);
    if output.messages.state == "available" && output.messages.pending.total > 0 {
        let total = output.messages.pending.total;
        let noun = if total == 1 { "message" } else { "messages" };
        let _ = writeln!(text, "  {total} pending {noun}");
    }
}

fn render_operation(text: &mut String, branch: &BranchSection) {
    if branch.operation.state != "in_progress" {
        return;
    }
    let action = branch.operation.action.as_deref().or(branch.operation.git_operation.as_deref()).unwrap_or("git");
    let step = branch.operation.step.as_deref().map_or_default(|step| format!(" · step {step}"));
    let target = branch.operation.target_branch.as_deref().map_or_default(|target| format!(" · target {target}"));
    let _ = writeln!(text, "⚠ Operation in progress: {action}{step}{target}");
    if let (Some(cont), Some(abort)) =
        (branch.operation.continue_command.as_deref(), branch.operation.abort_command.as_deref())
    {
        let _ = writeln!(text, "  continue: {cont} · abort: {abort}");
    }
}

fn render_checkout_note(text: &mut String, branch: &BranchSection) {
    let checkout = &branch.checkout;
    match checkout.state.as_str() {
        "other_worktree" => {
            let _ = writeln!(text, "  checked out at {} (other worktree)", checkout.path.as_deref().unwrap_or("?"));
        }
        "not_checked_out" => {
            let _ = writeln!(text, "  not checked out in any worktree");
        }
        "missing" => {
            let _ = writeln!(text, "⚠ worktree missing: {}", checkout.path.as_deref().unwrap_or("?"));
        }
        "unavailable" => {
            let _ = writeln!(text, "⚠ checkout unavailable: {}", checkout.detail.as_deref().unwrap_or("unknown error"));
        }
        _ => {}
    }
}

fn render_base_summary(text: &mut String, base: &BaseSection) {
    match base.state.as_str() {
        "configured" | "missing_parent" => {
            if base.state == "missing_parent" {
                let _ =
                    writeln!(text, "⚠ configured parent {} is missing locally", base.parent.as_deref().unwrap_or("?"));
            } else if let Some(relation) = &base.local {
                let _ = writeln!(text, "  {}", relation_summary(relation));
            }
            if let Some(relation) = &base.remote {
                let _ = writeln!(text, "  {}", relation_summary(relation));
            }
            if let Some(relation) = &base.start_local {
                let _ = writeln!(text, "  start point: {}", relation_summary(relation));
            }
        }
        "root" => {
            let _ = writeln!(text, "  root base branch (no parent)");
        }
        _ => {
            let _ = writeln!(
                text,
                "  base unavailable: {}",
                base.detail.as_deref().unwrap_or("branch has no configured parent")
            );
        }
    }
    if let Some(detail) = base.detail.as_deref()
        && base.state == "configured"
    {
        let _ = writeln!(text, "  {detail}");
    }
}

fn render_upstream_summary(text: &mut String, upstream: &UpstreamSection) {
    match upstream.state.as_str() {
        "configured" => {
            if let Some(relation) = &upstream.relation {
                let _ = writeln!(text, "  {}", relation_summary(relation));
            } else {
                let _ = writeln!(text, "  upstream {}", upstream.tracking_branch.as_deref().unwrap_or("upstream"));
            }
        }
        "unconfigured" => {
            let _ = writeln!(text, "  upstream not configured");
        }
        _ => {
            let _ = writeln!(text, "  upstream unavailable: {}", upstream.detail.as_deref().unwrap_or("unknown error"));
        }
    }
}

fn relation_summary(relation: &RelationSection) -> String {
    let raw = relation.reference.as_deref().unwrap_or("reference");
    let reference = raw.strip_prefix("refs/heads/").or_else(|| raw.strip_prefix("refs/remotes/")).unwrap_or(raw);
    let ahead = relation.ahead.unwrap_or_default();
    let behind = relation.behind.unwrap_or_default();
    let (warning, body) = match relation.state.as_str() {
        "identical" => ("", format!("up to date with {reference}")),
        "ahead" => ("", format!("{ahead} ahead of {reference}")),
        "behind" => ("⚠ ", format!("{behind} behind {reference}")),
        "diverged" => ("⚠ ", format!("diverged from {reference}: {ahead} ahead, {behind} behind")),
        "unrelated" => ("⚠ ", format!("unrelated history with {reference}")),
        "missing_ref" => ("⚠ ", format!("reference not found: {reference}")),
        _ => ("⚠ ", format!("unavailable for {reference}: {}", relation.detail.as_deref().unwrap_or("unknown error"))),
    };
    let suffix = if relation.source == "remote_tracking_last_fetch" { " · as last fetched" } else { "" };
    format!("{warning}{body}{suffix}")
}

fn render_changes_summary(text: &mut String, branch: &BranchSection) {
    let changes = &branch.changes;
    // A branch that is not checked out anywhere has no readable tree; the
    // checkout note in the summary already says so, without claiming clean.
    if changes.state == "unavailable" && branch.checkout.state == "not_checked_out" {
        return;
    }
    match changes.state.as_str() {
        "clean" => {
            let _ = writeln!(text, "  working tree clean");
        }
        "dirty" => {
            let mut counts = Vec::new();
            if changes.staged > 0 {
                counts.push(format!("{} staged", changes.staged));
            }
            if changes.unstaged > 0 {
                counts.push(format!("{} unstaged", changes.unstaged));
            }
            if changes.untracked > 0 {
                counts.push(format!("{} untracked", changes.untracked));
            }
            if changes.conflicts > 0 {
                let noun = if changes.conflicts == 1 { "conflict" } else { "conflicts" };
                counts.push(format!("{} {noun}", changes.conflicts));
            }
            let _ = writeln!(text, "  uncommitted changes: {}", counts.join(", "));
        }
        _ => {
            let _ = writeln!(text, "  changes unavailable: {}", changes.detail.as_deref().unwrap_or("unknown error"));
        }
    }
}

fn render_changes_detail(text: &mut String, changes: &ChangesSection) {
    if changes.state != "dirty" {
        return;
    }
    let _ = writeln!(text, "\nChanges");
    for (label, bucket) in [
        ("conflicts", ChangeBucket::Conflicts),
        ("staged", ChangeBucket::Staged),
        ("unstaged", ChangeBucket::Unstaged),
        ("untracked", ChangeBucket::Untracked),
    ] {
        let paths = changes
            .entries
            .iter()
            .filter(|entry| bucket_of(entry) == bucket)
            .map(|entry| entry.path.as_str())
            .collect::<Vec<_>>();
        if !paths.is_empty() {
            let _ = writeln!(text, "  {label:<10} {}", paths.join(", "));
        }
    }
    let omitted = changes.total.saturating_sub(changes.returned);
    if omitted > 0 {
        let _ = writeln!(text, "  … +{omitted} more not shown");
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChangeBucket {
    Conflicts,
    Staged,
    Unstaged,
    Untracked,
}

fn bucket_of(entry: &super::model::ChangeEntry) -> ChangeBucket {
    if entry.conflicted {
        ChangeBucket::Conflicts
    } else if entry.index == "?" {
        ChangeBucket::Untracked
    } else if entry.index != " " {
        ChangeBucket::Staged
    } else {
        ChangeBucket::Unstaged
    }
}

fn render_context(text: &mut String, context: &ContextSection) {
    if context.state != "available" {
        return;
    }
    let anchor = context.anchor.as_deref().map_or("none", short_id);
    let has_commits = context.commits.state == "available" && context.commits.total > 0;
    match context.note.state.as_str() {
        "present" => {
            let _ = writeln!(text, "\nIntent");
            if let Some(content) = context.note.content.as_deref() {
                let mut first = true;
                for line in content.lines() {
                    if first && line.is_empty() {
                        continue;
                    }
                    first = false;
                    if line.is_empty() {
                        let _ = writeln!(text);
                    } else {
                        let _ = writeln!(text, "  {line}");
                    }
                }
            }
            let mut meta = format!("planning note · anchor {anchor}");
            if let Some(updated) = context.note.updated_at {
                meta.push_str(&format!(" · updated {}", format_timestamp(updated)));
            }
            if context.note.truncated {
                meta.push_str(&format!(" · truncated; {} chars total", context.note.total_chars));
            }
            let _ = writeln!(text, "  ({meta})");
            if has_commits {
                let _ = writeln!(text, "  commits since the planning note:");
                render_context_commits(text, context);
            }
        }
        "absent" if has_commits => {
            let _ = writeln!(text, "\nIntent");
            let _ = writeln!(text, "  no planning note recorded yet");
            let _ = writeln!(text, "  commits since anchor {anchor}:");
            render_context_commits(text, context);
        }
        "unavailable" => {
            let _ = writeln!(
                text,
                "\nIntent: planning note unavailable: {}",
                context.note.detail.as_deref().unwrap_or("unknown error")
            );
            if has_commits {
                render_context_commits(text, context);
            }
        }
        _ => {
            if has_commits {
                let _ = writeln!(text, "\nCommits since anchor {anchor}");
                render_context_commits(text, context);
            }
        }
    }
    if context.commits.state == "unavailable" {
        let _ =
            writeln!(text, "  commits unavailable: {}", context.commits.detail.as_deref().unwrap_or("unknown error"));
    }
}

fn render_context_commits(text: &mut String, context: &ContextSection) {
    for entry in &context.commits.entries {
        let _ = writeln!(
            text,
            "    {} {} {}",
            entry.short_id,
            format_timestamp(entry.timestamp),
            truncate(&entry.subject, 72)
        );
    }
    let omitted = context.commits.total.saturating_sub(context.commits.returned);
    if omitted > 0 {
        let _ = writeln!(text, "    … {omitted} more omitted");
    }
}

/// Facts that are merely empty, rather than unavailable, collapse into one
/// closing sentence so they neither disappear nor compete with the summary.
fn render_quiet_line(text: &mut String, output: &StatusOutput) {
    let mut clauses: Vec<&str> = Vec::new();
    let note_absent = matches!(output.context.note.state.as_str(), "absent" | "no_anchor");
    if output.context.state == "available" && note_absent && output.context.commits.total == 0 {
        clauses.push("no planning note yet");
    }
    if output.messages.state == "available" && output.messages.pending.total == 0 {
        clauses.push("no pending messages");
    }
    if output.participants.state == "available" && output.participants.total == 0 {
        clauses.push("no participants registered");
    }
    if clauses.is_empty() {
        return;
    }
    let joined = clauses.join(" · ");
    let mut chars = joined.chars();
    let sentence = match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => joined,
    };
    let _ = writeln!(text, "\n{sentence}.");
}

pub(super) fn short_id(id: &str) -> &str {
    id.get(..id.len().min(7)).unwrap_or(id)
}

pub(super) fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let kept = text.chars().take(max_chars.saturating_sub(1)).collect::<String>();
    format!("{kept}…")
}

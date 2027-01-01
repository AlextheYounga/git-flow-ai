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
    render_branch(&mut text, &output.branch);
    render_base(&mut text, &output.base);
    render_upstream(&mut text, &output.upstream);
    render_context(&mut text, &output.context);
    human_coordination::render_messages(&mut text, &output.messages);
    human_coordination::render_participants(&mut text, &output.participants);
    human_coordination::render_worktrees(&mut text, &output.worktrees, &output.participants);
    human_coordination::render_skills(&mut text, &output.skills);
    if !output.attention.is_empty() {
        let _ = writeln!(text, "\nAttention");
        for item in &output.attention {
            let _ = writeln!(text, "  - {}", item.message);
        }
    }
    text
}

fn render_branch(text: &mut String, branch: &BranchSection) {
    let name = branch.name.as_deref().unwrap_or("detached HEAD");
    let kind = branch.topic_type.as_deref().or(branch.flow_role.as_deref()).map(|kind| format!(" ({kind})"));
    let head = branch.head.as_deref().map_or("unborn", short_id);
    let _ = writeln!(text, "Branch    {name}{} · HEAD {head}", kind.unwrap_or_default());
    let checkout = &branch.checkout;
    let worktree = match checkout.state.as_str() {
        "current" => format!(
            "{} (current{})",
            checkout.path.as_deref().unwrap_or("?"),
            if checkout.managed == Some(true) { ", managed" } else { "" }
        ),
        "other_worktree" => format!("{} (other worktree)", checkout.path.as_deref().unwrap_or("?")),
        "missing" => format!(
            "{} (missing: {})",
            checkout.path.as_deref().unwrap_or("?"),
            checkout.detail.as_deref().unwrap_or("unavailable")
        ),
        "not_checked_out" => "unavailable: branch is not checked out".to_owned(),
        _ => format!("unavailable: {}", checkout.detail.as_deref().unwrap_or("unknown error")),
    };
    let _ = writeln!(text, "Worktree  {worktree}");
    render_changes(text, &branch.changes);
    match branch.operation.state.as_str() {
        "in_progress" => {
            let action =
                branch.operation.action.as_deref().or(branch.operation.git_operation.as_deref()).unwrap_or("git");
            let step = branch.operation.step.as_deref().map_or_default(|step| format!(" · step {step}"));
            let target =
                branch.operation.target_branch.as_deref().map_or_default(|target| format!(" · target {target}"));
            let _ = writeln!(text, "Operation {action}{step}{target}");
            if let (Some(cont), Some(abort)) =
                (branch.operation.continue_command.as_deref(), branch.operation.abort_command.as_deref())
            {
                let _ = writeln!(text, "          continue: {cont} · abort: {abort}");
            }
        }
        "unavailable" if branch.checkout.present == Some(true) => {
            let _ = writeln!(
                text,
                "Operation unavailable: {}",
                branch.operation.detail.as_deref().unwrap_or("unknown error")
            );
        }
        _ => {}
    }
}

fn render_changes(text: &mut String, changes: &ChangesSection) {
    match changes.state.as_str() {
        "clean" => {
            let _ = writeln!(text, "Changes   clean");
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
                counts.push(format!("{} conflicts", changes.conflicts));
            }
            let _ = writeln!(text, "Changes   {}", counts.join(", "));
            let conflicts = changes
                .entries
                .iter()
                .filter(|entry| entry.conflicted)
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>();
            if !conflicts.is_empty() {
                let _ = writeln!(text, "          conflicts: {}", conflicts.join(", "));
            }
            let paths = changes
                .entries
                .iter()
                .filter(|entry| !entry.conflicted)
                .map(|entry| entry.path.as_str())
                .collect::<Vec<_>>();
            if !paths.is_empty() {
                let omitted = changes.total.saturating_sub(changes.returned);
                let suffix = if omitted > 0 { format!(" (+{omitted} more)") } else { String::new() };
                let _ = writeln!(text, "          paths: {}{suffix}", paths.join(", "));
            }
        }
        _ => {
            let _ = writeln!(text, "Changes   unavailable: {}", changes.detail.as_deref().unwrap_or("unknown error"));
        }
    }
}

fn render_base(text: &mut String, base: &BaseSection) {
    match base.state.as_str() {
        "configured" | "missing_parent" => {
            let parent = base.parent.as_deref().unwrap_or("?");
            let suffix = if base.state == "missing_parent" { " (local branch missing)" } else { "" };
            let _ = writeln!(text, "\nBase      configured parent: {parent}{suffix}");
            if let Some(relation) = &base.local {
                let _ = writeln!(text, "          local {}", relation_text(relation));
            }
            if let Some(relation) = &base.remote {
                let _ = writeln!(text, "          remote {}", relation_text(relation));
            }
            if let Some(relation) = &base.start_local {
                let _ = writeln!(text, "          start point {}", relation_text(relation));
            }
        }
        "root" => {
            let _ = writeln!(text, "\nBase      root base branch");
        }
        _ => {
            let detail = base.detail.as_deref().unwrap_or("branch has no configured parent");
            let _ = writeln!(text, "\nBase      unavailable: {detail}");
        }
    }
    if let Some(detail) = base.detail.as_deref()
        && base.state == "configured"
    {
        let _ = writeln!(text, "          {detail}");
    }
}

fn render_upstream(text: &mut String, upstream: &UpstreamSection) {
    match upstream.state.as_str() {
        "configured" => {
            let tracking = upstream.tracking_branch.as_deref().unwrap_or("upstream");
            let _ = writeln!(text, "\nUpstream  {tracking}");
            if let Some(relation) = &upstream.relation {
                let _ = writeln!(text, "          {}", relation_text(relation));
            }
        }
        "unconfigured" => {
            let _ = writeln!(text, "\nUpstream  not configured");
        }
        _ => {
            let _ =
                writeln!(text, "\nUpstream  unavailable: {}", upstream.detail.as_deref().unwrap_or("unknown error"));
        }
    }
}

fn relation_text(relation: &RelationSection) -> String {
    let raw = relation.reference.as_deref().unwrap_or("reference");
    let reference = raw.strip_prefix("refs/heads/").or_else(|| raw.strip_prefix("refs/remotes/")).unwrap_or(raw);
    let mut text = match relation.state.as_str() {
        "identical" => format!("up to date with {reference}"),
        "ahead" => {
            let ahead = relation.ahead.unwrap_or_default();
            if relation.includes_reference == Some(true) {
                format!("includes all {reference} commits · {ahead} ahead")
            } else {
                format!("{ahead} ahead of {reference}")
            }
        }
        "behind" => format!("{} behind {reference}", relation.behind.unwrap_or_default()),
        "diverged" => format!(
            "{} ahead, {} behind {reference} · diverged",
            relation.ahead.unwrap_or_default(),
            relation.behind.unwrap_or_default()
        ),
        "unrelated" => format!("unrelated history with {reference}"),
        "missing_ref" => format!("reference not found: {reference}"),
        _ => format!("unavailable for {reference}: {}", relation.detail.as_deref().unwrap_or("unknown error")),
    };
    if relation.source == "remote_tracking_last_fetch" {
        text.push_str(" · as last fetched");
    }
    text
}

fn render_context(text: &mut String, context: &ContextSection) {
    match context.state.as_str() {
        "available" => {
            let anchor = context.anchor.as_deref().map_or("none", short_id);
            match context.note.state.as_str() {
                "present" => {
                    let completeness = if context.note.truncated {
                        format!("truncated; {} chars total", context.note.total_chars)
                    } else {
                        "complete".to_owned()
                    };
                    let updated = context
                        .note
                        .updated_at
                        .map_or_else(String::new, |at| format!(" · updated {}", format_timestamp(at)));
                    let _ = writeln!(text, "\nContext   planning note from anchor {anchor} ({completeness}{updated})");
                    if let Some(content) = context.note.content.as_deref() {
                        for line in content.lines() {
                            let _ = writeln!(text, "            {line}");
                        }
                    }
                }
                "absent" => {
                    let _ = writeln!(text, "\nContext   anchor {anchor} · planning note absent");
                }
                "no_anchor" => {
                    let _ = writeln!(text, "\nContext   no planning note anchor");
                }
                _ => {
                    let _ = writeln!(
                        text,
                        "\nContext   planning note unavailable: {}",
                        context.note.detail.as_deref().unwrap_or("unknown error")
                    );
                }
            }
            if context.commits.state == "available" {
                if context.commits.total == 0 {
                    let _ = writeln!(text, "          no commits after anchor");
                } else {
                    let omitted = context.commits.total.saturating_sub(context.commits.returned);
                    let suffix = if omitted > 0 { format!(" · {omitted} more omitted") } else { String::new() };
                    let _ = writeln!(text, "          commits after anchor: {}{suffix}", context.commits.total);
                    for entry in &context.commits.entries {
                        let _ = writeln!(
                            text,
                            "            {} {} {}",
                            entry.short_id,
                            format_timestamp(entry.timestamp),
                            entry.subject
                        );
                    }
                }
            } else if context.commits.state == "unavailable" {
                let _ = writeln!(
                    text,
                    "          commits unavailable: {}",
                    context.commits.detail.as_deref().unwrap_or("unknown error")
                );
            }
        }
        _ => {
            let _ = writeln!(text, "\nContext   unavailable: {}", context.detail.as_deref().unwrap_or("unknown error"));
        }
    }
}

pub(super) fn short_id(id: &str) -> &str {
    id.get(..id.len().min(7)).unwrap_or(id)
}

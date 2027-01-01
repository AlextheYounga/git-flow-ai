use std::fmt::Write as _;

use unicode_width::UnicodeWidthStr;

use crate::chronology::format_timestamp;

use super::{
    model::{MessagesSection, SkillScopeSection, SkillsSection, StatusOutput, WorktreeEntry},
    render::truncate,
};

/// Pending branch messages are git-flow-only information that `git status`
/// cannot show. An empty inbox is left to the caller's closing quiet line.
pub(super) fn render_messages(text: &mut String, messages: &MessagesSection) {
    match messages.state.as_str() {
        "available" if messages.pending.total == 0 => {}
        "available" => {
            let _ = writeln!(text, "\nMessages ({} pending):", messages.pending.total);
            for message in &messages.pending.entries {
                let _ = writeln!(text, "  {} · {}", message.from, format_timestamp(message.created_at));
                for line in message.body.lines() {
                    let _ = writeln!(text, "    {line}");
                }
                if message.body_truncated {
                    let _ = writeln!(text, "    … message truncated");
                }
                let _ = writeln!(text, "    Reply: git flow messages reply {} \"...\"", short_message_id(&message.id));
            }
            if messages.pending.truncated {
                let omitted = messages.pending.total.saturating_sub(messages.pending.returned);
                let _ = writeln!(text, "  … {omitted} more pending messages");
            }
        }
        _ => {
            let _ = writeln!(text, "\nMessages unavailable: {}", messages.detail.as_deref().unwrap_or("unknown error"));
        }
    }
}

fn short_message_id(id: &str) -> &str {
    &id[..id.len().min(16)]
}

/// Show observed worktrees with detected recent activity and agent evidence.
/// Registration reports are history for `git flow agents list`, not sources
/// of current activity in this view.
pub(super) fn render_worktrees(text: &mut String, output: &StatusOutput, width: Option<usize>) {
    let worktrees = &output.worktrees;
    if worktrees.state != "available" {
        let _ = writeln!(text, "\nWorktrees unavailable: {}", worktrees.detail.as_deref().unwrap_or("unknown error"));
        return;
    }
    let branch = &output.branch;
    let own_path = branch.checkout.path.as_deref();
    let entries = ordered_worktrees(worktrees, own_path);
    let _ = writeln!(text, "\nWorktrees (observed now):");
    for entry in &entries {
        render_worktree(text, entry, output, width);
    }
    if worktrees.truncated {
        let omitted = worktrees.total.saturating_sub(worktrees.returned);
        let _ = writeln!(text, "  … {omitted} more worktrees");
    }
}

fn ordered_worktrees<'a>(
    worktrees: &'a super::model::WorktreesSection,
    own_path: Option<&str>,
) -> Vec<&'a WorktreeEntry> {
    let mut entries: Vec<&WorktreeEntry> = worktrees.entries.iter().collect();
    entries.sort_by_key(|entry| own_path.is_none_or(|path| entry.path != path));
    entries
}

fn render_worktree(text: &mut String, entry: &WorktreeEntry, output: &StatusOutput, width: Option<usize>) {
    let branch = &output.branch;
    let is_own = branch.checkout.path.as_deref() == Some(entry.path.as_str());
    let is_current = is_own && branch.checkout.state == "current";
    let marker = if is_own { "●" } else { "○" };
    let label = entry.branch.as_deref().unwrap_or(entry.path.as_str());
    let suffix = if is_current {
        " (this checkout)"
    } else if is_own {
        " (inspected branch)"
    } else if entry.main {
        " (main worktree)"
    } else {
        ""
    };
    let changes = changes_segment(entry);
    let heading = format!("  {marker} {label}{suffix}");
    let summary = format!("{heading} · {changes}");
    if width.is_some_and(|width| UnicodeWidthStr::width(summary.as_str()) > width) {
        let _ = writeln!(text, "{heading}\n    {changes}");
    } else {
        let _ = writeln!(text, "{summary}");
    }
    if !is_own && let (Some(at), Some(subject)) = (entry.last_commit_at, entry.last_commit_subject.as_deref()) {
        let _ = writeln!(text, "    {} · {}", format_timestamp(at), truncate(subject, 60));
    }
    render_activity(text, entry);
    let own_identity = output.messages.identity.as_deref();
    if let Some(identity) = entry.message_identity.as_deref()
        && Some(identity) != own_identity
    {
        let _ = writeln!(text, "      message identity: {identity}");
    }
}

fn changes_segment(entry: &WorktreeEntry) -> String {
    let untracked = entry.untracked_files.is_some_and(|count| count > 0);
    let Some(stat) = entry.diff_stat.as_ref() else {
        return entry.detail.clone().unwrap_or_else(|| "changes unavailable".to_owned());
    };
    if stat.files > 0 {
        let marker = if untracked { " ?" } else { "" };
        return format!("⇣{} +{} -{}{marker}", stat.files, stat.insertions, stat.deletions);
    }
    if untracked {
        return "untracked".to_owned();
    }
    "clean".to_owned()
}

fn render_activity(text: &mut String, entry: &WorktreeEntry) {
    if let Some(recent_at) = entry.recent_activity_at {
        match entry.recent_activity_source.as_deref() {
            Some(source) => {
                let _ = writeln!(text, "    recent activity: {source} at {}", format_timestamp(recent_at));
            }
            None => {
                let _ = writeln!(text, "    recent activity at {}", format_timestamp(recent_at));
            }
        }
    }
    for agent in &entry.agents {
        let mut parts = vec![format!("agent: {}", agent.harness)];
        if let Some(model) = agent.model.as_deref() {
            parts.push(format!("model: {model}"));
        }
        if let Some(last_active_at) = agent.last_activity_at {
            parts.push(format!("last active {}", format_timestamp(last_active_at)));
        }
        if let Some(session_id) = agent.session_id.as_deref() {
            parts.push(format!("session: {session_id}"));
        }
        if let Some(parent_session_id) = agent.parent_session_id.as_deref() {
            parts.push(format!("parent session: {parent_session_id}"));
        }
        if let Some(pid) = agent.pid {
            parts.push(format!("pid: {pid}"));
        }
        parts.push(format!("evidence: {}", agent.evidence));
        let _ = writeln!(text, "    {}", parts.join(" · "));
    }
}

/// Skill state is ambient setup, not branch information: report only scopes
/// and skills that need attention. Healthy scopes and current skills are
/// omitted so drift is not buried in normal installation state.
pub(super) fn render_skills(text: &mut String, skills: &SkillsSection) {
    let problems = [("global", &skills.global), ("local", &skills.local)]
        .into_iter()
        .filter_map(|(name, scope)| scope_problem(name, scope))
        .collect::<Vec<_>>();
    if problems.is_empty() {
        return;
    }
    let _ = writeln!(text, "\nSkills: {}", problems.join(" · "));
}

fn scope_problem(name: &str, scope: &SkillScopeSection) -> Option<String> {
    if scope.state != "available" {
        return Some(format!("{name} unavailable ({})", scope.detail.as_deref().unwrap_or("unknown error")));
    }
    if !scope.skills.is_empty() && scope.skills.iter().all(|skill| skill.status == "missing") {
        return None;
    }
    let problems = scope
        .skills
        .iter()
        .filter(|skill| skill.status != "up_to_date")
        .map(|skill| match skill.status.as_str() {
            "differs" => format!("{} differs", skill.name),
            _ => format!("{} missing", skill.name),
        })
        .collect::<Vec<_>>();
    if problems.is_empty() {
        return None;
    }
    Some(format!("{name}: {}", problems.join(", ")))
}

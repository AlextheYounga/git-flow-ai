use std::{fmt::Write as _, path::Path};

use unicode_width::UnicodeWidthStr;

use crate::{chronology::format_timestamp, git::same_path};

use super::{
    model::{MessagesSection, ParticipantEntry, SkillScopeSection, SkillsSection, StatusOutput, WorktreeEntry},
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

/// Show observed worktrees with participant reports, keeping Git observations
/// separate from registrations that may describe an earlier checkout.
pub(super) fn render_worktrees(text: &mut String, output: &StatusOutput, width: Option<usize>) {
    let worktrees = &output.worktrees;
    if worktrees.state != "available" {
        let _ = writeln!(text, "\nWorktrees unavailable: {}", worktrees.detail.as_deref().unwrap_or("unknown error"));
        return;
    }
    let branch = &output.branch;
    let own_path = branch.checkout.path.as_deref();
    let entries = ordered_worktrees(worktrees, own_path);
    let orphans =
        output.participants.entries.iter().filter(|participant| !is_nested(participant, &entries)).collect::<Vec<_>>();
    let _ = writeln!(text, "\nWorktrees (observed now):");
    for entry in &entries {
        render_worktree(text, entry, output, width);
    }
    for participant in &orphans {
        render_orphan_participant(text, participant);
    }
    if output.participants.state != "available" {
        let _ = writeln!(
            text,
            "  participants unavailable: {}",
            output.participants.detail.as_deref().unwrap_or("unknown error")
        );
    }
    if worktrees.truncated {
        let omitted = worktrees.total.saturating_sub(worktrees.returned);
        let _ = writeln!(text, "  … {omitted} more worktrees");
    }
    if output.participants.truncated {
        let omitted = output.participants.total.saturating_sub(output.participants.returned);
        let _ = writeln!(text, "  … {omitted} more participant reports");
    }
}

fn is_nested(participant: &ParticipantEntry, entries: &[&WorktreeEntry]) -> bool {
    entries.iter().any(|entry| entry.reported_participant_ids.contains(&participant.id))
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
    for participant_id in &entry.reported_participant_ids {
        if let Some(participant) =
            output.participants.entries.iter().find(|participant| &participant.id == participant_id)
        {
            render_participant(text, participant, Some(entry));
        }
    }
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

fn render_participant(text: &mut String, participant: &ParticipantEntry, worktree: Option<&WorktreeEntry>) {
    let label = participant_label(participant);
    let task = if participant.task.is_empty() { String::new() } else { format!(" — {}", participant.task) };
    let _ = writeln!(text, "    reported: {label}{task}");
    let location = match worktree {
        Some(entry) => participant
            .locations
            .iter()
            .find(|location| same_path(Path::new(&location.path), Path::new(&entry.path)))
            .filter(|location| location.branch != entry.branch),
        None => participant.locations.first(),
    };
    if let Some(location) = location {
        let reported = location.branch.as_deref().unwrap_or(&location.path);
        let _ = writeln!(text, "      reported on {reported}");
    }
    let _ = writeln!(text, "      model: {}", participant.model.as_deref().unwrap_or("not reported"));
    if let Some(contact) = participant.identity.as_deref().filter(|identity| !label.eq_ignore_ascii_case(identity)) {
        let _ = writeln!(text, "      contact: {contact}");
    }
    if let Some(activity) = participant.last_observed_activity.as_ref() {
        let _ = writeln!(text, "      last observed activity:");
        let _ = writeln!(text, "        {}", truncate(&activity.describe(), 120));
    }
}

fn render_orphan_participant(text: &mut String, participant: &ParticipantEntry) {
    let _ = writeln!(text, "  Participant without a matching worktree:");
    render_participant(text, participant, None);
}

fn participant_label(participant: &ParticipantEntry) -> String {
    participant.name.clone().or_else(|| participant.identity.clone()).unwrap_or_else(|| participant.id.clone())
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

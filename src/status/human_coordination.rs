use std::fmt::Write as _;

use crate::chronology::format_timestamp;

use super::{
    model::{
        BranchSection, MessagesSection, ParticipantEntry, ParticipantsSection, SkillScopeSection, SkillsSection,
        StatusOutput, WorktreeEntry,
    },
    render::{short_id, truncate},
};

/// Pending messages are expanded; an empty inbox is reported once by the
/// closing quiet line in the caller, not repeated here.
pub(super) fn render_messages(text: &mut String, messages: &MessagesSection) {
    match messages.state.as_str() {
        "available" if messages.pending.total == 0 => {}
        "available" => {
            let total = messages.pending.total;
            let noun = if total == 1 { "message" } else { "messages" };
            let _ = writeln!(text, "\nMessages ({total} pending {noun})");
            for message in &messages.pending.entries {
                let scope = if message.external { "external" } else { "local" };
                let _ = writeln!(
                    text,
                    "  * {} from {} [{scope}] · on commit {} · {}",
                    short_message_id(&message.id),
                    message.from,
                    short_id(&message.commit),
                    format_timestamp(message.created_at)
                );
                for line in message.body.lines() {
                    let _ = writeln!(text, "    {line}");
                }
                if message.body_truncated {
                    let _ = writeln!(text, "    … message truncated");
                }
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

pub(super) fn render_participants(text: &mut String, participants: &ParticipantsSection) {
    if participants.state != "available" {
        let _ =
            writeln!(text, "\nParticipants unavailable: {}", participants.detail.as_deref().unwrap_or("unknown error"));
        return;
    }
    if participants.total == 0 {
        return;
    }
    let _ = writeln!(text, "\nParticipants");
    for participant in &participants.entries {
        let label = participant_label(participant);
        let contact = participant
            .identity
            .as_deref()
            .filter(|identity| !label.eq_ignore_ascii_case(identity))
            .map_or_default(|identity| format!(" · contact: {identity}"));
        let model = participant
            .model
            .as_deref()
            .map_or_else(|| " · model: not reported".to_owned(), |model| format!(" · model: {model}"));
        let _ = writeln!(text, "  {label}{contact}{model}");
        let _ = writeln!(text, "    task: {}", participant.task);
        if !participant.locations.is_empty() {
            let locations = participant
                .locations
                .iter()
                .map(|location| match location.branch.as_deref() {
                    Some(branch) => format!("{} [{branch}]", location.path),
                    None => location.path.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(text, "    reported: {locations}");
        }
        if let Some(activity) = participant.last_observed_activity.as_ref() {
            let _ = writeln!(text, "    last observed activity: {}", truncate(&activity.describe(), 120));
        }
        let _ = writeln!(text, "    updated: {}", format_timestamp(participant.updated_at));
    }
    if participants.truncated {
        let omitted = participants.total.saturating_sub(participants.returned);
        let _ = writeln!(text, "  … {omitted} more participants");
    }
}

fn participant_label(participant: &ParticipantEntry) -> String {
    participant.name.clone().or_else(|| participant.identity.clone()).unwrap_or_else(|| participant.id.clone())
}

/// Worktrees lead with the branch, not the absolute path. The inspected
/// branch's own worktree comes first and omits the last-commit facts the
/// header already showed; the repeated message identity line is printed only
/// when it differs from the reader's own identity. A lone, unremarkable
/// current worktree adds nothing beyond the header and is omitted.
pub(super) fn render_worktrees(text: &mut String, output: &StatusOutput) {
    let worktrees = &output.worktrees;
    if worktrees.state != "available" {
        let _ = writeln!(text, "\nWorktrees unavailable: {}", worktrees.detail.as_deref().unwrap_or("unknown error"));
        return;
    }
    let branch = &output.branch;
    let own_identity = output.messages.identity.as_deref();
    let entries = ordered_worktrees(worktrees, branch);
    if !worth_showing(&entries, branch, own_identity) {
        return;
    }
    let _ = writeln!(text, "\nWorktrees");
    for entry in &entries {
        render_worktree(text, entry, output);
    }
    if worktrees.truncated {
        let omitted = worktrees.total.saturating_sub(worktrees.returned);
        let _ = writeln!(text, "  … {omitted} more worktrees");
    }
}

fn ordered_worktrees<'a>(
    worktrees: &'a super::model::WorktreesSection,
    branch: &BranchSection,
) -> Vec<&'a WorktreeEntry> {
    let own_path = branch.checkout.path.as_deref();
    let mut entries: Vec<&WorktreeEntry> = worktrees.entries.iter().collect();
    entries.sort_by_key(|entry| own_path.is_none_or(|path| entry.path != path));
    entries
}

fn worth_showing(entries: &[&WorktreeEntry], branch: &BranchSection, own_identity: Option<&str>) -> bool {
    if entries.len() != 1 {
        return true;
    }
    let only = entries[0];
    let is_own = branch.checkout.path.as_deref() == Some(only.path.as_str());
    let identity_differs = only.message_identity.as_deref().is_some_and(|identity| Some(identity) != own_identity);
    !is_own || identity_differs || !only.reported_participant_ids.is_empty() || only.detail.is_some()
}

fn render_worktree(text: &mut String, entry: &WorktreeEntry, output: &StatusOutput) {
    let branch = &output.branch;
    let is_own = branch.checkout.path.as_deref() == Some(entry.path.as_str());
    let glyph = if is_own { "●" } else { "○" };
    let label = entry.branch.as_deref().unwrap_or("(detached)");
    let mut markers = Vec::new();
    if is_own {
        markers.push(if branch.checkout.state == "current" { "this checkout" } else { "inspected branch" });
    }
    if entry.main && !is_own {
        markers.push("main worktree");
    }
    if entry.detached && entry.branch.is_none() {
        markers.push("detached");
    }
    let marker = if markers.is_empty() { String::new() } else { format!(" ({})", markers.join(", ")) };
    let changes = entry.changed_files.map_or_else(
        || entry.detail.clone().unwrap_or_else(|| "changes unavailable".to_owned()),
        |count| if count == 0 { "clean".to_owned() } else { format!("{count} changed") },
    );
    let commit = if is_own {
        String::new()
    } else {
        match (entry.last_commit_at, entry.last_commit_subject.as_deref()) {
            (Some(at), Some(subject)) => format!(" · {} · {}", format_timestamp(at), truncate(subject, 60)),
            _ => String::new(),
        }
    };
    let shown_label = if entry.branch.is_none() { entry.path.as_str() } else { label };
    let _ = writeln!(text, "  {glyph} {shown_label}{marker} · {changes}{commit}");
    let own_identity = output.messages.identity.as_deref();
    if let Some(identity) = entry.message_identity.as_deref()
        && Some(identity) != own_identity
    {
        let _ = writeln!(text, "    message identity: {identity}");
    }
    if !entry.reported_participant_ids.is_empty() {
        let labels = entry
            .reported_participant_ids
            .iter()
            .filter_map(|id| output.participants.entries.iter().find(|participant| participant.id == *id))
            .map(participant_label)
            .collect::<Vec<_>>();
        if !labels.is_empty() {
            let _ = writeln!(text, "    reported there: {}", labels.join(", "));
        }
    }
}

pub(super) fn render_skills(text: &mut String, skills: &SkillsSection) {
    let global = skill_scope_summary(&skills.global);
    let local = skill_scope_summary(&skills.local);
    let _ = writeln!(text, "\nSkills: global {global} · local {local}");
}

fn skill_scope_summary(scope: &SkillScopeSection) -> String {
    if scope.state != "available" {
        return format!("unavailable ({})", scope.detail.as_deref().unwrap_or("unknown error"));
    }
    if scope.skills.iter().all(|skill| skill.status == "up_to_date") {
        return "current".to_owned();
    }
    if scope.skills.iter().all(|skill| skill.status == "missing") {
        return "none installed".to_owned();
    }
    scope
        .skills
        .iter()
        .map(|skill| match skill.status.as_str() {
            "up_to_date" => format!("{} current", skill.name),
            "differs" => format!("{} differs", skill.name),
            _ => format!("{} missing", skill.name),
        })
        .collect::<Vec<_>>()
        .join(", ")
}
